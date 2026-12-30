// Optional browser regression test for chat-menu actions. Run like check-google-paste.cjs.
// Every request is intercepted locally. No account or network needed.
const { chromium } = require("playwright-core");
const fs = require("node:fs");
const path = require("node:path");
const assert = require("node:assert/strict");
const script = fs.readFileSync(path.join(__dirname, "../src/main.rs"), "utf8")
    .split('STATUS_SCRIPT: &str = r#"')[1].split('"#;')[0];

(async () => {
    const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH, args: ["--disable-dev-shm-usage", "--disable-gpu", "--disable-software-rasterizer"] });
    try {
        const page = await browser.newPage();
        await page.route("**/*", route => route.fulfill({
            contentType: "text/html",
            body: '<mws-conversation-list-item><a href="/web/conversations/abc"><h2>Ann</h2></a>' +
                '<button aria-haspopup="true">options</button></mws-conversation-list-item>',
        }));
        await page.goto("https://messages.google.com/web/conversations");
        await page.evaluate(() => {
            window.results = [];
            window.ipc = { postMessage: m => { if (/^action\|/.test(m)) results.push(m); } };
            const item = (text, run) => {
                const b = document.createElement("button");
                b.setAttribute("role", "menuitem");
                b.textContent = text;
                b.onclick = () => { document.querySelectorAll('[role="menuitem"]').forEach(e => e.remove()); run(); };
                document.body.append(b);
            };
            const row = () => document.querySelector("mws-conversation-list-item");
            const original = row().cloneNode(true);
            window.restore = () => { row()?.remove(); const r = original.cloneNode(true); r.querySelector("button").onclick = menu; document.body.append(r); };
            const menu = () => {
                item("Archive", () => { if (!window.ignore) row().remove(); });
                item("Block & report spam", () => {
                    if (window.ignore) return;
                    const d = document.createElement("mat-dialog-container");
                    d.id = "ask";
                    document.body.append(d);
                });
            };
            document.querySelector("button").onclick = menu;
        });
        await page.addScriptTag({ content: script });
        const seen = n => page.waitForFunction(n => results.length >= n, n, { timeout: 15000 });
        await page.evaluate(() => __smsDeskAction("abc", "archive"));
        await seen(1);
        await page.evaluate(() => { restore(); window.ignore = true; });
        await page.evaluate(() => __smsDeskAction("abc", "archive")); // click ignored
        await page.evaluate(() => __smsDeskAction("abc", "block"));   // no question appears
        await seen(3);
        await page.evaluate(() => { restore(); window.ignore = false; });
        page.evaluate(() => __smsDeskAction("abc", "block"));
        await seen(4);
        await page.evaluate(() => document.getElementById("ask").remove()); // cancelled
        await seen(5);
        await page.evaluate(() => restore());
        page.evaluate(() => __smsDeskAction("abc", "block"));
        await seen(6);
        await page.evaluate(() => { document.querySelector("mws-conversation-list-item").remove(); document.getElementById("ask").remove(); });
        await seen(7);
        const actions = await page.evaluate(() => results.filter(m => m.startsWith("action|")));
        assert.deepEqual(actions, [
            "action|ok|archive|Archive",
            "action|fail|archive|Google did not act on it",
            "action|fail|block|Google did not act on it",
            "action|ask|block|Block & report spam",
            "action|kept|block|Block & report spam",
            "action|ask|block|Block & report spam",
            "action|done|block|Block & report spam",
        ]);
        // The Archived list: none offered, ignored, read, empty, and unreadable.
        const archive = async (clicked, rows) => {
            await page.goto("https://messages.google.com/web/conversations");
            await page.evaluate(() => {
                window.results = [];
                window.ipc = { postMessage: m => { if (/^(archivelist|chats)\|/.test(m)) results.push(m); } };
            });
            await page.addScriptTag({ content: script });
            if (clicked !== null) await page.evaluate(([clicked, rows]) => {
                const a = document.createElement("button");
                a.setAttribute("role", "menuitem");
                a.textContent = "Archived";
                a.onclick = () => {
                    if (!clicked) return;
                    document.querySelectorAll("mws-conversation-list-item").forEach(e => e.remove());
                    document.body.insertAdjacentHTML("beforeend", rows);
                };
                document.body.append(a);
            }, [clicked, rows]);
            await page.evaluate(() => __smsDeskArchived());
            await page.waitForTimeout(1000);
            return page.evaluate(() => results);
        };
        const row = (href, name) => `<mws-conversation-list-item><a href="${href}"><h2>${name}</h2></a></mws-conversation-list-item>`;
        const lists = out => out.filter(m => m.startsWith("archivelist|"));
        assert.deepEqual(lists(await archive(null)), ["archivelist|fail|main menu not found"]);
        assert.deepEqual(lists(await archive(false, "")), ["archivelist|fail|the inbox stayed listed"]);
        const read = await archive(true, row("/web/conversations/old1", "Old Friend"));
        assert.match(lists(read)[0], /^archivelist\|ok\|old1\x1fOld Friend/);
        assert.ok(!read.some(m => m.startsWith("chats|") && m.includes("old1")), "archived chats reached the inbox list");
        assert.deepEqual(lists(await archive(true, "")), ["archivelist|ok|"]);
        assert.deepEqual(lists(await archive(true, row("/web/elsewhere", "No link"))), ["archivelist|fail|its chats have no links"]);
        console.log("Google chat actions: ok");
    } finally {
        await browser.close();
    }
})().catch(e => { console.error(e); process.exit(1); });
