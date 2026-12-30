// Optional browser regression test. Run with Node, playwright-core and Chromium.
// Every request is intercepted locally. The prompt's markup is assumed, not taken from Google.
const { chromium } = require("playwright-core");
const fs = require("node:fs");
const path = require("node:path");
const assert = require("node:assert/strict");
const script = fs.readFileSync(path.join(__dirname, "../src/main.rs")).toString().split('STATUS_SCRIPT: &str = r#"')[1].split('"#;')[0];

async function check() {
    const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH, args: ["--disable-gpu"] });
    try {
        const page = await browser.newPage();
        const body = "<mws-messages-list><mws-message-wrapper><button>Use here</button></mws-message-wrapper></mws-messages-list>";
        await page.route("**/*", r => r.fulfill({ contentType: "text/html", body }));
        await page.addInitScript(() => { window.sent = []; window.ipc = { postMessage: m => window.sent.push(m) }; });
        await page.addInitScript(script);
        await page.goto("https://messages.google.com/web/conversations");
        const last = () => page.evaluate(() => window.sent.filter(m => m.startsWith("elsewhere|")).pop());
        await page.waitForTimeout(700);
        // A button inside a message is not the prompt.
        assert.equal(await last(), "elsewhere|0");
        await page.evaluate(() => {
            const d = document.createElement("mat-dialog-container");
            d.innerHTML = "<button> Use here </button>";
            d.firstChild.onclick = () => d.remove();
            document.body.append(d);
        });
        await page.waitForTimeout(900);
        assert.equal(await last(), "elsewhere|1");
        await page.evaluate(() => window.__smsDeskUseHere());
        await page.waitForTimeout(900);
        assert.equal(await last(), "elsewhere|0");
        console.log("Google active elsewhere: ok");
    } finally {
        await browser.close();
    }
}
check().catch(e => { console.error(e); process.exit(1); });
