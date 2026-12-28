// Optional browser regression test for the macOS send path. Run like check-google-paste.cjs.
// The mock Send button ignores scripted clicks, as Google's does.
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
            body: "<mws-message-compose><textarea></textarea><mws-message-send-button>" +
                "<button style='width:80px;height:30px'>Send</button></mws-message-send-button></mws-message-compose>",
        }));
        await page.goto("https://messages.google.com/web/conversations/abc");
        const results = [];
        await page.exposeFunction("toApp", async message => {
            if (message.startsWith("click|")) {
                const [x, y] = message.slice(6).split(",").map(Number);
                await page.mouse.click(x, y);
            } else if (message.startsWith("send|")) results.push(message);
        });
        await page.evaluate(() => {
            window.__grapevineNativeClick = true;
            window.ipc = { postMessage: m => window.toApp(m) };
            window.sent = [];
            document.querySelector("button").onclick = e => {
                if (!e.isTrusted) return;
                const box = document.querySelector("textarea");
                sent.push(box.value);
                box.value = "";
            };
        });
        await page.addScriptTag({ content: script });
        await page.evaluate(() => __smsDeskSend("abc", "hello"));
        await page.waitForTimeout(300);
        assert.deepEqual(results, ["send|ok|"]);
        assert.deepEqual(await page.evaluate(() => sent), ["hello"]);
        console.log("Google native click send: ok");
    } finally {
        await browser.close();
    }
})().catch(e => { console.error(e); process.exit(1); });
