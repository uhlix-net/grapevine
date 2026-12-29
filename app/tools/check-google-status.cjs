// Optional browser regression test. Run with Node, playwright-core and Chromium.
// Every request is intercepted locally. The status markup follows Google's own templates.
const { chromium } = require("playwright-core");
const fs = require("node:fs");
const path = require("node:path");
const assert = require("node:assert/strict");
const script = fs.readFileSync(path.join(__dirname, "../src/main.rs")).toString().split('STATUS_SCRIPT: &str = r#"')[1].split('"#;')[0];

const icon = state => `<mws-icon data-e2e-${state}-status-icon></mws-icon>`;
const message = (out, text, status) => `<mws-message-wrapper is-outgoing="${out}">` +
    `<div class="text-msg-content">${text}</div>` +
    (status === undefined ? "" : `<mws-message-status><div data-e2e-message-status>${status}</div></mws-message-status>`) +
    "</mws-message-wrapper>";

async function check() {
    const browser = await chromium.launch({
        executablePath: process.env.CHROMIUM_PATH,
        args: ["--disable-dev-shm-usage", "--disable-gpu", "--disable-software-rasterizer"],
    });
    try {
        const page = await browser.newPage();
        const body = "<mws-messages-list>" +
            message(true, "one", icon("read")) +
            message(true, "two", icon("delivered")) +
            message(true, "three", icon("sent")) +
            message(true, "four", icon("sending")) +
            message(true, "five", "<span> SMS </span>") +
            message(true, "six", "<span> Read by Ann </span>") +
            message(true, "seven", "<span>Edited</span>") +
            message(true, "eight") +
            message(false, "nine", "<span> SMS </span>") +
            message(true, "ten", icon("sent")) +
            "</mws-messages-list>";
        await page.route("**/*", route => route.fulfill({ contentType: "text/html", body }));
        await page.goto("https://messages.google.com/web/conversations/abc");
        await page.evaluate(() => {
            window.reports = [];
            window.ipc = { postMessage: msg => { if (msg.startsWith("msgs|")) reports.push(msg); } };
        });
        await page.addScriptTag({ content: script });
        const sentFields = () => page.evaluate(() => (reports.at(-1) || "").split("|").slice(3).join("|")
            .split("\x1e").map(r => r.split("\x1f")[1]).join(" "));
        const expect = async wanted => {
            for (let i = 0; i < 80 && await sentFields() !== wanted; i++) await page.waitForTimeout(100);
            assert.equal(await sentFields(), wanted);
        };
        await expect("1r 1d 1s 1p 1s 1r 1 1 0 1s");
        // The last message moves on to delivered, then read, with no new message.
        const move = state => page.evaluate(html => {
            document.querySelectorAll("[data-e2e-message-status]")[8].innerHTML = html;
        }, icon(state));
        await move("delivered");
        await expect("1r 1d 1s 1p 1s 1r 1 1 0 1d");
        await move("read");
        await expect("1r 1d 1s 1p 1s 1r 1 1 0 1r");
        console.log("Google message status: ok");
    } finally {
        await browser.close();
    }
}
check().catch(e => { console.error(e); process.exit(1); });
