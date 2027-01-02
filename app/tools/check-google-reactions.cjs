// Optional browser regression test for reacting to Google messages. Run like check-google-paste.cjs.
// The page is a stand-in built from the names in Google's own code. No account or network needed.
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
        await page.route("**/*", route => route.fulfill({ contentType: "text/html; charset=utf-8", body: "<mws-messages-list></mws-messages-list>" }));
        await page.exposeFunction("realClick", (x, y) => page.mouse.click(x, y));
        const open = async setup => {
            await page.goto("https://messages.google.com/web/conversations/abc");
            await page.evaluate(() => {
                window.results = [];
                window.reports = [];
                window.ipc = { postMessage: m => {
                    if (m.startsWith("react|")) results.push(m);
                    if (m.startsWith("msgs|")) reports.push(m);
                    if (m.startsWith("newclick|")) realClick(...m.slice(9).split(",").map(Number));
                } };
            });
            await page.addScriptTag({ content: script });
            await page.evaluate(setup => {
                const list = document.querySelector("mws-messages-list");
                const words = { "👍": "like", "❤️": "love", "😂": "laugh" };
                window.chosen = setup.chosen || "";
                window.draw = w => {
                    w.querySelector("mw-message-reactions-display")?.remove();
                    w.querySelector(".text-msg-content").removeAttribute("aria-label");
                    if (!chosen) return;
                    // A usual reaction is animated (no emoji in it); others show the emoji.
                    const inner = words[chosen] ? "<mws-lottie-animation></mws-lottie-animation>"
                        : `<span data-e2e-reaction-emoji><img alt="${chosen}"></span>`;
                    w.insertAdjacentHTML("beforeend", `<mw-message-reactions-display><span data-e2e-reaction>${inner}</span></mw-message-reactions-display>`);
                    w.querySelector(".text-msg-content").setAttribute("aria-label", `Ann said hello. You reacted with ${words[chosen] || chosen}.`);
                };
                for (const key of setup.keys || ["m1"]) {
                    list.insertAdjacentHTML("beforeend", `<mws-message-wrapper msg-id="${key}" is-outgoing="false" style="display:block;padding:20px">` +
                        '<div class="text-msg-content">hello</div></mws-message-wrapper>');
                    const w = list.lastElementChild;
                    draw(w);
                    if (setup.control === false) continue;
                    const opener = document.createElement("button");
                    opener.setAttribute("data-e2e-message-reactions-menu", "");
                    opener.textContent = "react";
                    w.append(opener);
                    // Google draws the list of choices outside the message.
                    opener.onclick = () => {
                        const box = document.createElement("div");
                        box.setAttribute("data-e2e-message-reactions-selector", "");
                        for (const e of ["👍", "❤️", "😂", "😮", "😢", "😡"]) {
                            const b = document.createElement("button");
                            b.setAttribute("data-e2e-message-reaction", e);
                            b.textContent = e;
                            b.setAttribute("aria-pressed", String(chosen === e));
                            b.onclick = ev => {
                                if (setup.dead || (setup.real && !ev.isTrusted)) return;
                                chosen = chosen === e ? "" : e;
                                const finish = () => { box.remove(); draw(w); };
                                // "slow": taken at once, shown seconds later.
                                if (setup.slow) setTimeout(finish, setup.slow); else finish();
                            };
                            box.append(b);
                        }
                        box.onkeydown = ev => { if (ev.key === "Escape") box.remove(); };
                        document.body.append(box);
                    };
                }
            }, setup);
        };
        const react = async (emoji, key = "m1") => {
            await page.evaluate(([key, emoji]) => __smsDeskReact("abc", key, emoji), [key, emoji]);
            assert.equal(await page.locator("[data-e2e-message-reactions-selector]").count(), 0, "the list was left open");
            return page.evaluate(() => results.splice(0).join(";"));
        };
        // The reactions field of the latest report (kind, sent, sender, text, time, media, quote, key, reactions).
        const shown = async () => {
            await page.waitForTimeout(1500);
            return page.evaluate(() => (reports.at(-1) || "").split("\x1f")[8]);
        };
        await open({});
        assert.equal(await react("👍"), "react|ok|");
        assert.equal(await shown(), "👍=1");
        assert.equal(await react("❤"), "react|ok|"); // without the emoji style mark
        assert.equal(await shown(), "❤️=1");
        assert.equal(await react("❤️"), "react|ok|"); // the same again takes it back
        assert.equal(await shown(), "");
        await open({ chosen: "🎉" });
        assert.equal(await shown(), "🎉=1");
        assert.match(await react("👎"), /^react\|fail\|Google does not offer 👎/);
        await open({ real: true });
        assert.equal(await react("😂"), "react|ok|");
        for (const slow of [2000, 4500]) {
            await open({ slow });
            assert.equal(await react("😂"), "react|ok|");
            assert.equal(await page.evaluate(() => chosen), "😂", "a second click undid the reaction");
        }
        await open({ dead: true });
        assert.equal(await react("😂"), "react|fail|Google didn't show the reaction");
        await open({ control: false });
        assert.match(await react("👍"), /^react\|fail\|no reaction button was found/);
        await open({ keys: ["m1", "m1"] });
        assert.match(await react("👍"), /no longer on the page/);
        await open({});
        assert.match(await react("👍", "m2"), /no longer on the page/);
        assert.match(await react("👍", ""), /no longer on the page/);
        assert.equal(await page.evaluate(() => chosen), "");
        console.log("Google reactions: ok");
    } finally {
        await browser.close();
    }
})().catch(e => { console.error(e); process.exit(1); });
