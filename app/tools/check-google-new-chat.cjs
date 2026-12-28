// Optional browser regression test for starting a chat. Run like check-google-paste.cjs.
// Every request is intercepted locally. The mock's layout is assumed, not Google's.
const { chromium } = require("playwright-core");
const fs = require("node:fs");
const path = require("node:path");
const assert = require("node:assert/strict");
const script = fs.readFileSync(path.join(__dirname, "../src/main.rs"), "utf8")
    .split('STATUS_SCRIPT: &str = r#"')[1].split('"#;')[0];

(async () => {
    const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH });
    try {
        const page = await browser.newPage();
        await page.route("**/*", route => route.fulfill({
            contentType: "text/html",
            body: "<a href='/web/conversations/new'>Start chat</a><main></main>",
        }));
        await page.goto("https://messages.google.com/web/conversations");
        const got = [];
        await page.exposeFunction("toApp", async m => {
            if (m.startsWith("newclick|")) {
                const [x, y] = m.slice(9).split(",").map(Number);
                await page.mouse.click(x, y);
            } else if (/^(contacts|newchat|dump)\|/.test(m)) got.push(m);
        });
        await page.evaluate(() => {
            window.ipc = { postMessage: m => window.toApp(m) };
            const people = [["Ann Secret", "+1 555 0001"], ["Bob", "+1 555 0002"]];
            const draw = q => {
                document.querySelector("#list").innerHTML = people.filter(p => (p[0] + p[1]).includes(q))
                    .map(p => "<mw-contact-row style='display:block'><button><div>" + p[0] + "</div><div>" + p[1] + "</div></button></mw-contact-row>").join("");
                document.querySelectorAll("#list button").forEach((b, i) => b.onclick = e => {
                    if (window.trustedOnly && !e.isTrusted) return;
                    history.pushState({}, "", "/web/conversations/chat" + i);
                });
            };
            document.querySelector("a").onclick = e => {
                e.preventDefault();
                history.pushState({}, "", "/web/conversations/new");
                document.querySelector("main").innerHTML = "<mw-new-conversation-container><input></mw-new-conversation-container><div id=list></div>";
                document.querySelector("input").oninput = ev => draw(ev.target.value);
                draw("");
            };
        });
        await page.addScriptTag({ content: script });
        const wait = async prefix => { for (let i = 0; i < 100; i++) { const m = got.find(x => x.startsWith(prefix)); if (m) { got.length = 0; return m; } await page.waitForTimeout(100); } throw Error("no " + prefix); };
        await page.evaluate(() => __smsDeskContacts(""));
        await page.evaluate(() => __smsDeskContacts(""));
        assert.equal(await wait("contacts|"), "contacts|Ann Secret\x1f+1 555 0001\x1eBob\x1f+1 555 0002");
        await page.evaluate(() => __smsDeskContacts("Bob"));
        await page.evaluate(() => __smsDeskContacts("Bob"));
        assert.equal(await wait("contacts|"), "contacts|Bob\x1f+1 555 0002");
        await page.evaluate(() => __smsDeskStartChat("Ann Secret", "+1 555 0001")); // no longer listed
        assert.equal(await wait("newchat|"), "newchat|");
        await page.evaluate(() => { window.trustedOnly = true; });
        await page.evaluate(() => __smsDeskStartChat("Bob", "+1 555 0002"));
        assert.equal(await wait("newchat|"), "newchat|chat0");
        await page.evaluate(() => { document.querySelector("a").click(); window.trustedOnly = false; });
        await page.evaluate(() => __smsDeskStartChat("", "555 0002"));
        assert.equal(await wait("newchat|"), "newchat|chat0");
        await page.evaluate(() => __smsDeskDump());
        const dump = await wait("dump|");
        assert(dump.includes("mw-contact-row") && !dump.includes("Secret") && !dump.includes("0001"));
        console.log("Google new chat: ok");
    } finally {
        await browser.close();
    }
})().catch(e => { console.error(e); process.exit(1); });
