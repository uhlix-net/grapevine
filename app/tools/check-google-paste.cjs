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
            const hidden = control.cloneNode(true);
            hidden.style.display = "none";
            control.before(hidden);
            hidden.querySelector("button").onclick = () => clicks.push("hidden");
            window.trusted = 0;
            button.onclick = event => {
                if (!event.isTrusted) return;
                trusted++;
                if (carousel.querySelector(".thumbnail-progress-spinner") || !carousel.firstChild) early = true;
                clicks.push(box.innerText);
                box.replaceChildren();
                carousel.replaceChildren();
            };
        });
        const prepare = (text, token) => page.evaluate(args => window.__smsDeskPhoto(...args),
            ["abc", text, png, null, token, true]);
        const click = async at => {
            assert.match(at, /^at:\d+,\d+$/);
            const [x, y] = at.slice(3).split(",").map(Number);
            for (const type of ["mouseMoved", "mousePressed", "mouseReleased"]) {
                await session.send("Input.dispatchMouseEvent", {
                    type, x, y, button: type === "mouseMoved" ? "none" : "left",
                    buttons: type === "mousePressed" ? 1 : 0, clickCount: type === "mouseMoved" ? 0 : 1,
                });
            }
        };
        const finish = token => page.evaluate(t => window.__smsDeskPhotoResult(t), token);
        for (const [text, token] of [["", 8], ["carousel", 9]]) {
            await click(await prepare(text, token));
            assert.equal(await finish(token), "sent");
            assert.equal(await finish(token), "missing");
        }
        assert.deepEqual(await page.evaluate(() => [results.at(-1), clicks, early, pastes, trusted]),
            ["photo|9|ok|", ["", caption, "via input", "native", "", "carousel"], false, 2, 2]);
        const at = await prepare("", 10);
        await page.evaluate(() => window.history.pushState({}, "", "/web/conversations/other"));
        await click(at);
        assert.equal(await finish(10), "missed");
        assert.equal(await page.evaluate(() => trusted), 2);
        // The full-size request finds the picture behind a thumbnail the app was sent.
        const full = await page.evaluate(async () => {
            history.pushState({}, "", "/web/conversations/abc");
            const list = document.createElement("mws-messages-list");
            const canvas = document.createElement("canvas");
            canvas.width = 1200; canvas.height = 900;
            const img = new Image();
            img.src = canvas.toDataURL("image/png");
            await img.decode();
            const wrapper = document.createElement("mws-message-wrapper");
            const part = document.createElement("mws-image-message-part");
            part.append(img); wrapper.append(part); list.append(wrapper); document.body.append(list);
            const sent = [];
            window.ipc = { postMessage: msg => sent.push(msg) };
            const size = async data => {
                const i = new Image(); i.src = "data:image/jpeg;base64," + data; await i.decode();
                return [i.naturalWidth, i.naturalHeight];
            };
            await new Promise(r => setTimeout(r, 1500));
            const report = sent.find(m => m.startsWith("msgs|"));
            const key = report.split("\x1f").at(-1).split("\x1e")[0];
            window.__smsDeskFullPhoto("not-a-picture", 1);
            window.__smsDeskFullPhoto(key, 2);
            const answers = sent.filter(m => m.startsWith("full|"));
            return [await size(key), answers.length, answers[0].split("|")[1], await size(answers[0].split("|")[2])];
        });
        assert.deepEqual(full, [[480, 360], 1, "2", [1200, 900]]);
        // A newly selected, short virtual list only hydrates after a scroll
        // notification. No message is sent or received to trigger the refresh.
        await page.evaluate(() => {
            history.pushState({}, "", "/web/conversations/history");
            const list = document.querySelector("mws-messages-list");
            list.replaceChildren();
            window.reports = [];
            window.ipc = { postMessage: m => reports.push(m) };
            list.addEventListener("scroll", () => {
                list.innerHTML = '<mws-message-wrapper><mws-text-message-part><img alt="👍"></mws-text-message-part>' +
                    '<span class="timestamp">8:05 AM</span></mws-message-wrapper>' +
                    '<mws-message-wrapper><span class="text-msg-content">Yes <span role="img" aria-label="🎉"></span></span></mws-message-wrapper>' +
                    '<mws-message-wrapper><span class="reaction"><img alt="🙃"></span><span class="timestamp">8:06 AM</span></mws-message-wrapper>';
            }, { once: true });
            window.__smsDeskRefresh("history");
        });
        await page.waitForFunction(() => reports.some(m => m.startsWith("msgs|history|1|") && m.includes("👍")));
        const messages = await page.evaluate(() => reports.filter(m => m.startsWith("msgs|history|1|")).at(-1)
            .split("|")[3].split("\x1e").map(r => r.split("\x1f").slice(3, 6)));
        assert.deepEqual(messages, [["👍", "8:05 AM", ""], ["Yes 🎉", "", ""]]);
        console.log("Google history, emoji, photo paste and trusted file selection checks passed.");
    } finally {
        await browser.close();
    }
}

check().catch(error => { console.error(error); process.exitCode = 1; });
