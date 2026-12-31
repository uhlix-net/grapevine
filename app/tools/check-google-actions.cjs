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
            window.ipc = { postMessage: m => { if (/^(action|dialog)\|/.test(m)) results.push(m); } };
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
        // A dialog the app can ask for itself: cancelled, ignored clicks, then confirmed.
        await page.exposeFunction("trusted", (x, y) => page.mouse.click(x, y));
        const ask = async (mode, choice, checked) => {
            await page.evaluate(mode => {
                restore(); results.length = 0; document.getElementById("ask")?.remove();
                window.ipc.postMessage = m => m.startsWith("newclick|") ? trusted(...m.slice(9).split(",").map(Number)) : /^(action|dialog)\|/.test(m) && results.push(m);
                document.querySelector("button").onclick = () => {
                    const b = document.createElement("button");
                    b.setAttribute("role", "menuitem");
                    b.textContent = "Block & report spam";
                    document.body.append(b);
                    b.onclick = () => {
                        b.remove();
                        const d = document.createElement("mat-dialog-container");
                        d.id = "ask";
                        d.innerHTML = '<h2 mat-dialog-title>Block Ann?</h2><p>No more messages.</p>' +
                            '<label><input type="checkbox" checked> Report spam</label><button>Cancel</button><button>OK</button>';
                        document.body.append(d);
                        const [cancel, ok] = d.querySelectorAll("button");
                        cancel.onclick = () => d.remove();
                        ok.onclick = e => {
                            if (mode === "real" && !e.isTrusted) return;
                            window.reported = d.querySelector("input").checked;
                            document.querySelector("mws-conversation-list-item").remove();
                            d.remove();
                        };
                    };
                };
            }, mode);
            page.evaluate(() => __smsDeskAction("abc", "block")).catch(() => {});
            await seen(1);
            await page.evaluate(([c, k]) => __smsDeskAnswer(c, k), [choice, checked]);
            await seen(2);
            return page.evaluate(() => results);
        };
        const question = "dialog|Block Ann?\x1eNo more messages.\x1eCancel\x1fOK\x1eReport spam\x1f1";
        for (const choice of [-1, 0])
            assert.deepEqual(await ask("", choice, [true]), [question, "action|cancelled|block|Block & report spam"]);
        assert.deepEqual(await ask("", 1, [false]), [question, "action|done|block|Block & report spam"]);
        assert.equal(await page.evaluate(() => window.reported), false);
        assert.deepEqual(await ask("real", 1, [true]), [question, "action|done|block|Block & report spam"]);
        assert.equal(await page.evaluate(() => window.reported), true);
        assert.deepEqual(actions, [
            "action|ok|archive|Archive",
            "action|fail|archive|Google did not act on it",
            "action|fail|block|Google did not act on it",
            "action|ask|block|Block & report spam",
            "action|kept|block|Block & report spam",
            "action|ask|block|Block & report spam",
            "action|done|block|Block & report spam",
        ]);
        // Archived chats, in the box Google puts over the inbox (its own attribute names).
        await page.exposeFunction("realClick", (x, y) => page.mouse.click(x, y));
        const archive = async (setup, call) => {
            await page.goto("https://messages.google.com/web/conversations");
            await page.evaluate(() => {
                window.results = [];
                window.ipc = { postMessage: m => {
                    if (/^archive(list|open)\|/.test(m)) results.push(m);
                    if (m.startsWith("newclick|")) realClick(...m.slice(9).split(",").map(Number));
                } };
            });
            await page.addScriptTag({ content: script });
            await page.evaluate(setup => {
                if (setup === "none") return;
                const a = document.createElement("button");
                a.setAttribute("role", "menuitem");
                a.textContent = "Archived";
                a.onclick = () => {
                    if (setup === "ignored") return;
                    const box = document.createElement("mw-archived-conversations");
                    box.setAttribute("data-e2e-archived-conversations", "");
                    const fill = () => { for (const [name, time] of [["Old Friend", "Dec 3"], ["Gym", "Nov 1"]]) {
                        box.insertAdjacentHTML("beforeend", `<div data-e2e-archived-conversation><h2 data-e2e-archived-conversation-name>${name}</h2>` +
                            `<mws-conversation-snippet>bye</mws-conversation-snippet><mws-relative-timestamp>${time}</mws-relative-timestamp>` +
                            '<button data-e2e-unarchive-button>Unarchive</button></div>');
                    } };
                    const wire = () => box.querySelectorAll("[data-e2e-archived-conversation]").forEach(row => {
                        // "real": only a real click counts. "dead": nothing does.
                        row.querySelector("button").onclick = e => {
                            if (setup === "dead" || (setup === "real" && !e.isTrusted)) return;
                            const name = row.querySelector("h2").textContent;
                            row.remove();
                            document.body.insertAdjacentHTML("beforeend",
                                `<mws-conversation-list-item><a href="/web/conversations/back1"><h2>${name}</h2></a></mws-conversation-list-item>`);
                        };
                    });
                    // "slow": the rows arrive from the phone some seconds after the box.
                    if (setup === "slow") setTimeout(() => { fill(); wire(); }, 5000);
                    else if (setup !== "empty") { fill(); wire(); }
                    document.body.append(box);
                };
                document.body.append(a);
                document.addEventListener("keydown", e => { if (e.key === "Escape") document.querySelector("mw-archived-conversations")?.remove(); });
            }, setup);
            await page.evaluate(call);
            assert.equal(await page.locator("mw-archived-conversations").count(), 0, "the box was left open");
            return page.evaluate(() => results);
        };
        const list = () => __smsDeskArchived();
        assert.deepEqual(await archive("none", list), ["archivelist|fail|main menu not found"]);
        assert.deepEqual(await archive("ignored", list), ["archivelist|fail|Google's archived list didn't open"]);
        assert.deepEqual(await archive("empty", list), ["archivelist|ok|"]);
        assert.deepEqual(await archive("two", list),
            ["archivelist|ok|archived~0\x1fOld Friend\x1fbye\x1fDec 3\x1f0\x1earchived~1\x1fGym\x1fbye\x1fNov 1\x1f0"]);
        assert.match((await archive("slow", list))[0], /^archivelist\|ok\|archived~0\x1fOld Friend/);
        // Unarchiving puts the chat back in the inbox, whose id for it is reported.
        assert.deepEqual(await archive("two", () => __smsDeskUnarchive("Gym", "Nov 1")), ["archiveopen|unarchived|back1"]);
        assert.deepEqual(await archive("real", () => __smsDeskUnarchive("Gym", "Nov 1")), ["archiveopen|unarchived|back1"]);
        assert.deepEqual(await archive("dead", () => __smsDeskUnarchive("Gym", "Nov 1")), ["archiveopen|fail|Google did not unarchive it"]);
        console.log("Google chat actions: ok");
    } finally {
        await browser.close();
    }
})().catch(e => { console.error(e); process.exit(1); });
