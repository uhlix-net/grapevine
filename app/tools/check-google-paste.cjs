// Optional browser regression test. Run with Node, playwright-core and Chromium.
// Every request is intercepted locally. No account, real clipboard or network needed.
const { chromium } = require("playwright-core");
const fs = require("node:fs");
const path = require("node:path");
const assert = require("node:assert/strict");
const read = file => fs.readFileSync(path.join(__dirname, "../src", file));
const script = read("main.rs").toString().split('STATUS_SCRIPT: &str = r#"')[1].split('"#;')[0];
const png = read("icons/grapevine-v2.png").toString("base64");

async function check() {
    const browser = await chromium.launch({
        executablePath: process.env.CHROMIUM_PATH,
        args: ["--disable-dev-shm-usage", "--disable-gpu", "--disable-software-rasterizer"],
    });
    try {
        const page = await browser.newPage();
        await page.route("**/*", route => route.fulfill({
            contentType: "text/html",
            body: "<mws-message-compose><textarea></textarea><mws-message-send-button>" +
                "<button>Send</button></mws-message-send-button></mws-message-compose>",
        }));
        await page.goto("https://messages.google.com/web/conversations/abc");
        await page.evaluate(() => {
            window.results = [];
            window.clicks = [];
            window.ipc = { postMessage: msg => { if (msg.startsWith("photo|")) results.push(msg); } };
            window.box = document.querySelector("textarea");
            window.root = box.parentElement;
            window.stage = file => {
                if (file?.type !== "image/png" || !file.size) throw Error("Missing PNG");
                if (!window.ignore) root.append(document.createElement("mws-attachment-preview"));
            };
            box.onpaste = e => stage(e.clipboardData.files[0]);
            document.querySelector("button").onclick = () => {
                clicks.push(box.value);
                box.value = "";
                root.querySelector("mws-attachment-preview").remove();
            };
        });
        await page.addScriptTag({ content: script });
        const send = (caption, token, id = "abc") => page.evaluate(async args => {
            await window.__smsDeskPhoto(...args);
            return [results.at(-1), clicks];
        }, [id, caption, png, null, token]);

        assert.deepEqual(await send("", 1), ["photo|1|ok|", [""]]);
        const caption = 'Caption "test" 🐈';
        assert.deepEqual(await send(caption, 2), ["photo|2|ok|", ["", caption]]);
        assert.match((await send("wrong chat", 3, "xyz"))[0], /^photo\|3\|fail/);
        await page.evaluate(() => box.value = "existing draft");
        assert.match((await send("draft", 4))[0], /^photo\|4\|fail/);
        await page.evaluate(() => { box.value = ""; window.ignore = true; });
        assert.match((await send("no preview", 5))[0], /^photo\|5\|fail/);
        await page.evaluate(() => {
            window.ignore = false;
            const input = document.createElement("input");
            input.type = "file";
            input.accept = "image/*";
            input.onchange = () => stage(input.files[0]);
            root.append(input);
        });
        assert.deepEqual(await send("via input", 6), ["photo|6|ok|", ["", caption, "via input"]]);
        console.log("Google photo paste checks passed.");
    } finally {
        await browser.close();
    }
}

check().catch(error => { console.error(error); process.exitCode = 1; });
