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
        // Match WebView2: this page ignores synthetic changes and recreates
        // the textarea when a real PNG is selected.
        await page.evaluate(() => {
            const input = root.querySelector("input");
            input.value = "";
            input.onchange = event => {
                if (!event.isTrusted) return;
                const old = box;
                window.box = document.createElement("textarea");
                old.replaceWith(box);
                stage(input.files[0]);
            };
            input.dispatchEvent(new Event("change", { bubbles: true }));
            assertNoPreview();
            function assertNoPreview() {
                if (root.querySelector("mws-attachment-preview")) throw Error("Synthetic change accepted");
            }
        });
        const session = await page.context().newCDPSession(page);
        const picker = id => session.send("Runtime.evaluate", {
            expression: 'window.__smsDeskPhotoInput(' + JSON.stringify(id) + ')',
            awaitPromise: true, returnByValue: false,
        });
        assert.equal((await picker("wrong")).result.subtype, "null");
        await page.evaluate(() => box.value = "existing");
        assert.equal((await picker("abc")).result.subtype, "null");
        await page.evaluate(() => box.value = "");
        const { result } = await picker("abc");
        assert.equal(result.subtype, "node");
        const objectId = result.objectId;
        await session.send("DOM.setFileInputFiles", {
            objectId, files: [path.resolve(__dirname, "../src/icons/grapevine-v2.png")],
        });
        await session.send("Runtime.releaseObject", { objectId });
        await page.evaluate(() => window.__smsDeskPhoto("abc", "native", null, null, 7));
        assert.deepEqual(await page.evaluate(() => [results.at(-1), clicks]),
            ["photo|7|ok|", ["", caption, "via input", "native"]]);
        // A contenteditable composer has a bubbling paste handler on its
        // parent. The preview is a button in an attachment carousel.
        await page.evaluate(() => {
            root.replaceChildren();
            const list = document.createElement("mws-attachments-list");
            const carousel = document.createElement("mws-horizontal-carousel");
            list.append(carousel);
            const editor = document.createElement("mws-autosize-textarea");
            window.box = document.createElement("div");
            box.contentEditable = "true";
            box.setAttribute("role", "textbox");
            box.setAttribute("data-e2e-message-input-box", "");
            editor.append(box);
            const control = document.createElement("mws-message-send-button");
            const button = document.createElement("button");
            button.setAttribute("data-e2e-send-text-button", "");
            button.textContent = "Send";
            control.append(button);
            root.append(list, editor, control);
            window.pastes = 0;
            window.early = false;
            root.parentElement.addEventListener("paste", event => {
                const file = event.clipboardData.items[0]?.getAsFile();
                if (file?.type !== "image/png") return;
                event.preventDefault();
                pastes++;
                const item = document.createElement("mws-attachment-item");
                const thumb = document.createElement("button");
                thumb.className = "thumbnail-button";
                const image = document.createElement("img");
                image.src = URL.createObjectURL(file);
                thumb.append(image);
                const remove = document.createElement("button");
                remove.setAttribute("data-e2e-attachment-remove-button", "");
                const spinner = document.createElement("div");
                spinner.className = "thumbnail-progress-spinner";
                item.append(thumb, remove, spinner);
                carousel.append(item);
                setTimeout(() => spinner.remove(), 450);
            });
            button.onclick = () => {
                if (carousel.querySelector(".thumbnail-progress-spinner") || !carousel.firstChild) early = true;
                clicks.push(box.innerText);
                box.replaceChildren();
                carousel.replaceChildren();
            };
        });
        assert.deepEqual(await send("", 8), ["photo|8|ok|", ["", caption, "via input", "native", ""]]);
        assert.deepEqual(await send("carousel", 9), ["photo|9|ok|", ["", caption, "via input", "native", "", "carousel"]]);
        assert.deepEqual(await page.evaluate(() => [early, pastes]), [false, 2]);
        console.log("Google photo paste and trusted file selection checks passed.");
    } finally {
        await browser.close();
    }
}

check().catch(error => { console.error(error); process.exitCode = 1; });
