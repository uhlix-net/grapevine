// Optional browser regression test for group chats: sender names, starting a group, and
// sending where Google's button only takes a real click (Linux). Run like check-google-paste.cjs.
// The page is a stand-in built from the names in Google's own code. No account or network needed.
const { chromium } = require("playwright-core");
const fs = require("node:fs");
const path = require("node:path");
const assert = require("node:assert/strict");
const script = fs.readFileSync(path.join(__dirname, "../src/main.rs"), "utf8")
    .split('STATUS_SCRIPT: &str = r#"')[1].split('"#;')[0];

(async () => {
    const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH, args: ["--disable-dev-shm-usage", "--disable-gpu"] });
    try {
        const page = await browser.newPage();
        await page.route("**/*", route => route.fulfill({ contentType: "text/html; charset=utf-8", body: "<main></main>" }));
        const results = [];
        await page.exposeFunction("toApp", async m => {
            if (m.startsWith("click|") || m.startsWith("newclick|")) {
                const [x, y] = m.split("|")[1].split(",").map(Number);
                await page.mouse.click(x, y);
            } else results.push(m);
        });
        const open = async (url, html) => {
            results.length = 0;
            await page.goto("https://messages.google.com/web/" + url);
            await page.evaluate(html => {
                document.querySelector("main").innerHTML = html;
                window.ipc = { postMessage: m => window.toApp(m) };
            }, html);
        };
        const until = async test => { for (let i = 0; i < 200 && !test(); i++) await page.waitForTimeout(100); };

        // Names: Google shows one above the first message of a run.
        const message = (id, name, text) => `<mws-message-wrapper data-e2e-message-id="${id}" data-e2e-message-outgoing="false" class="incoming">` +
            (name ? `<div class="participant-display-name"><span class="participant-display-name-text">${name}</span></div>` : "") +
            `<mws-text-message-part><div class="text-msg-content">${text}</div></mws-text-message-part></mws-message-wrapper>`;
        await open("conversations/abc", `<mws-message-wrapper></mws-message-wrapper>`);
        await page.evaluate(html => document.querySelector("main").innerHTML =
            `<mws-conversation-container><mws-messages-list>${html}</mws-messages-list></mws-conversation-container>`,
            message("1", "Ann Lee", "hello") + message("2", "", "again"));
        await page.addScriptTag({ content: script });
        await until(() => results.some(r => r.startsWith("msgs|") && r.includes("again")));
        const records = results.filter(r => r.startsWith("msgs|")).pop().split("|").slice(3).join("|").split("\x1e");
        assert.deepEqual(records.map(r => r.split("\x1f")[2]), ["Ann Lee", ""]);
        console.log("Google group sender name: ok");

        // A group: Start group, two people, a name, Next.
        const start = async (named) => {
            await open("conversations/new", `<button id="start">Start group chat</button>
                <div data-e2e-input-contact></div><input data-e2e-contact-input>
                <div id="name"></div><div id="rows"></div><div id="next"></div>`);
            await page.evaluate(named => {
                const people = [["Ann", "+15550001"], ["Bob", "+15550002"]];
                const box = document.querySelector("[data-e2e-contact-input]");
                let group = false, chosen = 0;
                window.made = null;
                window.presses = 0;
                document.querySelector("#start").onclick = () => { group = true; };
                box.oninput = () => {
                    const rows = document.querySelector("#rows");
                    rows.innerHTML = people.filter(p => p[1].includes(box.value) || p[0].includes(box.value))
                        .map(p => `<mw-contact-row><button><span class="name">${p[0]}</span><br><span>${p[1]}</span></button></mw-contact-row>`).join("");
                    rows.querySelectorAll("button").forEach(b => b.onclick = () => {
                        if (!group) return;
                        document.querySelector("[data-e2e-input-contact]").insertAdjacentHTML("beforeend", `<span class="contact-chip">x</span>`);
                        chosen++;
                        rows.innerHTML = "";
                        box.value = "";
                        if (chosen === 2) {
                            if (named) document.querySelector("#name").innerHTML = "<input data-e2e-group-name-input>";
                            document.querySelector("#next").innerHTML = "<button data-e2e-next-button>Next</button>";
                            document.querySelector("[data-e2e-next-button]").onclick = () => {
                                presses++;
                                made = { chosen, name: document.querySelector("[data-e2e-group-name-input]")?.value ?? null };
                                // The phone takes a while to make the group.
                                setTimeout(() => history.pushState({}, "", "/web/conversations/g42"), 5000);
                            };
                        }
                    });
                };
            }, named);
            await page.addScriptTag({ content: script });
        };
        for (const named of [true, false]) {
            await start(named);
            await page.evaluate(() => __smsDeskStartGroup([["Ann", "+15550001"], ["Bob", "+15550002"]], "Trail crew"));
            await until(() => results.some(r => r.startsWith("group|")));
            assert.deepEqual(results.filter(r => r.startsWith("group|")), [`group|ok|g42|${named ? 1 : 0}`]);
            assert.deepEqual(await page.evaluate(() => made), { chosen: 2, name: named ? "Trail crew" : null });
            assert.equal(await page.evaluate(() => presses), 1);
        }
        // A typed number, whose row shows the contact's real name.
        await start(true);
        await page.evaluate(() => __smsDeskStartGroup([["", "+15550001"], ["Bob", "+15550002"]], ""));
        await until(() => results.some(r => r.startsWith("group|")));
        assert.deepEqual(results.filter(r => r.startsWith("group|")), ["group|ok|g42|0"]);
        await start(true);
        await page.evaluate(() => __smsDeskStartGroup([["Cat", "+15550009"]], ""));
        await until(() => results.some(r => r.startsWith("group|")));
        assert.match(results.find(r => r.startsWith("group|")), /^group\|fail\|Cat was not found/);
        console.log("Google group creation: ok");

        // Linux: the group chat's Send button ignores scripted clicks; one real click sends.
        for (const tag of ["mw-message-send-button", "mws-message-send-button"]) {
            await open("conversations/abc", `<mws-message-compose><textarea></textarea><${tag}>
                <button data-e2e-send-text-button style="width:80px;height:30px">MMS</button></${tag}></mws-message-compose>`);
            await page.evaluate(real => {
                window.__grapevineLinuxClick = true;
                window.sent = [];
                document.querySelector("button").onclick = e => {
                    if (real && !e.isTrusted) return;
                    const box = document.querySelector("textarea");
                    sent.push([box.value, e.isTrusted]);
                    box.value = "";
                };
            }, tag.startsWith("mw-"));
            await page.addScriptTag({ content: script });
            await page.evaluate(() => __smsDeskSend("abc", "hello group"));
            await until(() => results.some(r => r.startsWith("send|")));
            assert.deepEqual(results.filter(r => r.startsWith("send|")), ["send|ok|"]);
            assert.deepEqual(await page.evaluate(() => sent), [["hello group", tag.startsWith("mw-")]]);
        }
        // A real click that never lands: the scripted way still sends, once.
        await open("conversations/abc", `<mws-message-compose><textarea></textarea><mw-message-send-button>
            <button data-e2e-send-text-button style="width:80px;height:30px">SMS</button></mw-message-send-button></mws-message-compose>`);
        await page.evaluate(() => {
            window.__grapevineLinuxClick = true;
            window.sent = [];
            window.ipc = { postMessage: m => { if (!m.startsWith("click|")) window.toApp(m); } };
            document.querySelector("button").onclick = () => {
                const box = document.querySelector("textarea");
                sent.push(box.value);
                box.value = "";
            };
        });
        await page.addScriptTag({ content: script });
        await page.evaluate(() => __smsDeskSend("abc", "one to one"));
        await until(() => results.some(r => r.startsWith("send|")));
        assert.deepEqual(results.filter(r => r.startsWith("send|")), ["send|ok|"]);
        assert.deepEqual(await page.evaluate(() => sent), ["one to one"]);
        console.log("Google group send on Linux: ok");
    } finally {
        await browser.close();
    }
})().catch(e => { console.error(e); process.exit(1); });
