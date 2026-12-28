//! Sending through Google's page with real input. Google's message box ignores the made-up
//! events a page script can produce, so the app types and presses keys the way the browser's
//! own keyboard and mouse do, through WebView2's DevTools protocol. Small page helpers (in
//! `STATUS_SCRIPT`) only find, focus and check things. Every step runs on the window's thread,
//! one after another. Message text is never logged and never reported back.

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::{json, Value};
use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2;
use windows_core::HSTRING;

/// Which build sent a failure note, so a note the person passes on says which build it came from.
pub const TAG: &str = "real typing, build 25";

/// How a send ended.
pub enum Outcome {
    /// Sent, or a reason it wasn't (the same words the page path reports).
    Done(bool, String),
    /// The real-input path couldn't be used (or typed nothing): send the old way instead.
    /// `reply_opened` says whether the page's Reply is already open for it.
    Fallback { reply_opened: bool },
}

/// The message being replied to on the page.
pub struct ReplyTo {
    pub key: String,
    pub from_end: usize,
    pub snippet: String,
}

struct Flow {
    core: ICoreWebView2,
    id: String,
    text: String,
    reply: Option<ReplyTo>,
    report: RefCell<Option<Box<dyn FnOnce(Outcome)>>>,
}

impl Flow {
    fn end(&self, outcome: Outcome) {
        if let Some(f) = self.report.borrow_mut().take() {
            f(outcome);
        }
    }
    fn fail(&self, why: impl Into<String>) {
        self.end(Outcome::Done(false, why.into()));
    }
}

/// One DevTools protocol call; `then` gets its JSON answer, or why it failed.
fn call(core: &ICoreWebView2, method: &str, params: Value, then: impl FnOnce(Result<String, String>) + 'static) {
    let then = Rc::new(RefCell::new(Some(then)));
    let later = then.clone();
    let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |res, answer| {
        if let Some(f) = later.borrow_mut().take() {
            f(res.map(|_| answer).map_err(|e| format!("{:#x}", e.code().0)));
        }
        Ok(())
    }));
    let started =
        unsafe { core.CallDevToolsProtocolMethod(&HSTRING::from(method), &HSTRING::from(params.to_string()), &handler) };
    if let Err(e) = started {
        if let Some(f) = then.borrow_mut().take() {
            f(Err(format!("{:#x}", e.code().0)));
        }
    }
}

/// Runs a page expression (awaiting its promise) and gives back the text it returned.
fn eval(core: &ICoreWebView2, expression: String, then: impl FnOnce(Result<String, String>) + 'static) {
    let params = json!({ "expression": expression, "awaitPromise": true, "returnByValue": true });
    call(core, "Runtime.evaluate", params, move |r| {
        then(r.and_then(|answer| {
            let v: Value = serde_json::from_str(&answer).map_err(|_| "unreadable answer".to_owned())?;
            if v.get("exceptionDetails").is_some() {
                return Err("page helper error".to_owned());
            }
            Ok(v["result"]["value"].as_str().unwrap_or("").to_owned())
        }))
    });
}

/// A page helper call with its arguments written as JSON (which page scripts read as is).
fn helper(name: &str, args: &[Value]) -> String {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    format!("window.{name} ? window.{name}({}) : 'missing'", args.join(","))
}

/// Sends `text` to the open Google chat `id` (as a reply to `reply` when given). `report` is
/// called once, when it's over.
pub fn google_send(core: ICoreWebView2, id: String, text: String, reply: Option<ReplyTo>, report: impl FnOnce(Outcome) + 'static) {
    let flow = Rc::new(Flow { core, id, text, reply, report: RefCell::new(Some(Box::new(report))) });
    // The page thinks it has the keyboard even while the app's own window has it.
    let f = flow.clone();
    call(&flow.core, "Emulation.setFocusEmulationEnabled", json!({ "enabled": true }), move |r| match r {
        Ok(_) => open_reply(f),
        Err(_) => f.end(Outcome::Fallback { reply_opened: false }),
    });
}

fn open_reply(flow: Rc<Flow>) {
    let Some(r) = &flow.reply else { return prepare(flow) };
    let js = helper(
        "__smsDeskReplyOpen",
        &[json!(flow.id), json!(r.key), json!(r.from_end), json!(r.snippet)],
    );
    let f = flow.clone();
    eval(&flow.core, js, move |r| match r.as_deref() {
        Ok("ok") => prepare(f),
        Ok("missing") | Err(_) => f.end(Outcome::Fallback { reply_opened: false }),
        Ok(other) => {
            let why = other.strip_prefix("fail:").unwrap_or(other).to_owned();
            f.fail(why)
        }
    });
}

fn prepare(flow: Rc<Flow>) {
    let reply_opened = flow.reply.is_some();
    let js = helper("__smsDeskPrepare", &[json!(flow.id)]);
    let f = flow.clone();
    eval(&flow.core, js, move |r| match r.as_deref() {
        Ok("ok") => type_text(f),
        Ok("missing") | Err(_) => f.end(Outcome::Fallback { reply_opened }),
        Ok(other) => {
            let why = other.strip_prefix("fail:").unwrap_or(other).to_owned();
            f.fail(why)
        }
    });
}

fn type_text(flow: Rc<Flow>) {
    let reply_opened = flow.reply.is_some();
    let f = flow.clone();
    call(&flow.core, "Input.insertText", json!({ "text": flow.text }), move |r| match r {
        Ok(_) => check_typed(f),
        Err(_) => f.end(Outcome::Fallback { reply_opened }),
    });
}

fn check_typed(flow: Rc<Flow>) {
    let reply_opened = flow.reply.is_some();
    let js = helper("__smsDeskTyped", &[json!(flow.text)]);
    let f = flow.clone();
    eval(&flow.core, js, move |r| match r.as_deref() {
        Ok("ok") => press_enter(f),
        // Nothing arrived: the old way may still manage.
        Ok("empty") | Ok("missing") | Err(_) => f.end(Outcome::Fallback { reply_opened }),
        // Something else is in the box (an older draft joined to it, say): sending that could
        // send the wrong words or the same words twice.
        Ok(other) => {
            let sizes = other.strip_prefix("other:").unwrap_or("");
            f.fail(format!(
                "the page's message box held different text after typing ({sizes} characters), so nothing was sent; {TAG}"
            ))
        }
    });
}

fn key(core: &ICoreWebView2, down: bool, then: impl FnOnce(Result<String, String>) + 'static) {
    let params = if down {
        json!({ "type": "keyDown", "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13,
                "nativeVirtualKeyCode": 13, "text": "\r", "unmodifiedText": "\r" })
    } else {
        json!({ "type": "keyUp", "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13, "nativeVirtualKeyCode": 13 })
    };
    call(core, "Input.dispatchKeyEvent", params, then);
}

fn press_enter(flow: Rc<Flow>) {
    let f = flow.clone();
    key(&flow.core, true, move |_| {
        let g = f.clone();
        key(&f.core, false, move |_| wait_sent(g, 3000, false, String::new()));
    });
}

/// Waits for the text to leave the box. After Enter, a miss moves on to the Send button; after
/// the click, a miss is the end.
fn wait_sent(flow: Rc<Flow>, ms: u32, clicked: bool, button: String) {
    let js = helper("__smsDeskWaitSent", &[json!(flow.text), json!(ms)]);
    let f = flow.clone();
    eval(&flow.core, js, move |r| match r.as_deref() {
        Ok("sent") => f.end(Outcome::Done(true, String::new())),
        _ if !clicked => click_send(f),
        _ => f.fail(format!(
            "the page didn't send it; typed for real, then Enter and a click on \"{button}\" did nothing; {TAG}"
        )),
    });
}

fn click_send(flow: Rc<Flow>) {
    let js = helper("__smsDeskSendAt", &[]);
    let f = flow.clone();
    eval(&flow.core, js, move |r| {
        let answer = r.unwrap_or_default();
        let Some(at) = answer.strip_prefix("at:") else {
            let kind = answer.strip_prefix("none:").unwrap_or("");
            let kind = if kind.is_empty() { String::new() } else { format!(" (box \"{kind}\")") };
            return f.fail(format!("the page didn't send it; typed for real, Enter did nothing and no Send button was found{kind}; {TAG}"));
        };
        // "x,y:label:kind"
        let mut parts = at.splitn(3, ':');
        let xy = parts.next().unwrap_or("");
        let label = parts.next().unwrap_or("").to_owned();
        let (x, y) = xy.split_once(',').unwrap_or(("", ""));
        let (Ok(x), Ok(y)) = (x.parse::<f64>(), y.parse::<f64>()) else {
            return f.fail(format!("the page didn't send it; the Send button's place was unreadable; {TAG}"));
        };
        mouse(f, x, y, label);
    });
}

fn mouse(flow: Rc<Flow>, x: f64, y: f64, label: String) {
    let core = flow.core.clone();
    mouse_click(&core, x, y, move || wait_sent(flow, 4000, true, label));
}

fn mouse_click(core: &ICoreWebView2, x: f64, y: f64, done: impl FnOnce() + 'static) {
    let moved = json!({ "type": "mouseMoved", "x": x, "y": y, "button": "none", "buttons": 0 });
    let pressed = json!({ "type": "mousePressed", "x": x, "y": y, "button": "left", "buttons": 1, "clickCount": 1 });
    let released = json!({ "type": "mouseReleased", "x": x, "y": y, "button": "left", "buttons": 0, "clickCount": 1 });
    let c2 = core.clone();
    call(core, "Input.dispatchMouseEvent", moved, move |_| {
        let c3 = c2.clone();
        call(&c2, "Input.dispatchMouseEvent", pressed, move |_| {
            call(&c3, "Input.dispatchMouseEvent", released, move |_| done());
        });
    });
}

/// One real click at a point of the page.
pub fn click(core: &ICoreWebView2, x: f64, y: f64) {
    mouse_click(core, x, y, || {});
}

/// For `--screenshot` runs: whether the DevTools protocol answers in this WebView2 at all
/// (no page or message is involved). Prints one line.
pub fn plumbing_check(core: &ICoreWebView2) {
    call(core, "Browser.getVersion", json!({}), |r| match r {
        Ok(answer) => {
            let v: Value = serde_json::from_str(&answer).unwrap_or(Value::Null);
            println!("devtools protocol: ok ({})", v["product"].as_str().unwrap_or("?"));
        }
        Err(e) => println!("devtools protocol: failed ({e})"),
    });
}

/// WebView2's real file selection works even if the site discards scripted
/// change events. The temporary file is created only for a verified picker
/// and lives through the page's asynchronous send confirmation.
pub fn google_photo(
    core: ICoreWebView2,
    id: String,
    caption: String,
    image: std::sync::Arc<crate::photo::ClipboardImage>,
    reply: Option<ReplyTo>,
    token: u64,
    fail: impl FnOnce(String) + 'static,
) {
    let target = helper("__smsDeskPhotoInput", &[json!(id)]);
    let expression = match reply {
        Some(r) => format!(
            "(async()=>{{if(location.origin!=='https://messages.google.com'||await ({})!=='ok')return 'noreply';return {target}}})()",
            helper("__smsDeskReplyOpen", &[json!(id), json!(r.key), json!(r.from_end), json!(r.snippet)])
        ),
        None => target,
    };
    let c = core.clone();
    call(&core, "Emulation.setFocusEmulationEnabled", json!({"enabled":true}), move |_| {
        let core = c.clone();
        let params = json!({"expression":expression,"awaitPromise":true,"returnByValue":false});
        call(&c, "Runtime.evaluate", params, move |response| {
            let result = response.ok().and_then(|s| serde_json::from_str::<Value>(&s).ok());
            let Some(result) = result.filter(|v| v.get("exceptionDetails").is_none()) else {
                return fail("Google’s message box could not be checked.".into());
            };
            let node = &result["result"];
            if node["value"] == "noreply" {
                return fail("Could not open Reply. Cancel the quote to send without it.".into());
            }
            let Some(object) = node["objectId"].as_str().filter(|_| node["subtype"] == "node") else {
                // Some versions of Messages only provide a paste listener.
                let script = image.google_script(&id, &caption, None, token);
                return send_photo_draft(core, script, token, None, fail);
            };
            let file = tempfile::Builder::new().prefix("grapevine-").suffix(".png").tempfile();
            let Ok(mut file) = file else { return fail("Could not prepare the image for Google.".into()) };
            use std::io::Write;
            if file.write_all(&image.png).is_err() {
                return fail("Could not prepare the image for Google.".into());
            }
            let path = file.into_temp_path();
            let params = json!({"objectId":object, "files":[path.to_string_lossy()]});
            let release = json!({"objectId":object});
            let c = core.clone();
            call(&core, "DOM.setFileInputFiles", params, move |r| {
                call(&c, "Runtime.releaseObject", release, |_| {});
                if r.is_err() {
                    return fail("Google could not attach the PNG. Check the draft in Google’s page.".into());
                }
                // Never repeat the upload or send a caption by itself.
                let js = helper("__smsDeskPhoto", &[json!(id), json!(caption), Value::Null, Value::Null, json!(token), json!(true)]);
                send_photo_draft(c, js, token, Some(path), fail);
            });
        });
    });
}

/// The Google Send control ignores JavaScript clicks. Use one browser click
/// after the page verifies the chat, attachment, caption and target. Never
/// retry a click when the result is uncertain.
fn send_photo_draft(
    core: ICoreWebView2,
    script: String,
    token: u64,
    file: Option<tempfile::TempPath>,
    fail: impl FnOnce(String) + 'static,
) {
    let c = core.clone();
    eval(&core, script, move |result| {
        let Ok(answer) = result else { return fail("Could not prepare the Google image draft.".into()) };
        // Preparation errors are reported directly by the page over IPC.
        if answer.is_empty() { return; }
        let point = answer.strip_prefix("at:").and_then(|p| p.split_once(','))
            .and_then(|(x, y)| Some((x.parse::<u32>().ok()?, y.parse::<u32>().ok()?)));
        let Some((x, y)) = point else { return fail("Google’s image Send button was unavailable.".into()) };
        let result_core = c.clone();
        mouse_click(&c, x.into(), y.into(), move || {
            eval(&result_core, helper("__smsDeskPhotoResult", &[json!(token)]), move |r| {
                drop(file);
                match r.as_deref() {
                    Ok("sent") => {}
                    Ok("missed") => fail("The Send button moved. Check the draft in Google’s page.".into()),
                    _ => fail("Send unconfirmed. Check the conversation before retrying.".into()),
                }
            });
        });
    });
}
