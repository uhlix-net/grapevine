//! Grapevine — a tiny native window for Google Messages for Web and Signal.
//!
//! The page is shown by the web engine the system already has, so no browser is bundled:
//! Microsoft Edge WebView2 on Windows (see `desktop.rs`) and WebKitGTK on Linux (see `linux.rs`).

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::path::{Path, PathBuf};

#[cfg(any(windows, target_os = "macos"))]
mod capture;
#[cfg(windows)]
mod cdp;
mod combined;
mod files;
mod linkpreview;
mod photo;
#[cfg(target_os = "linux")]
mod linux;
mod protocols;
mod shell;
mod signal;
mod theme;
mod update;
mod desktop;

pub const APP_NAME: &str = "Grapevine";
/// What the app was called before; its data folder is carried over (see `app_folder`).
#[cfg_attr(not(windows), allow(dead_code))]
const OLD_APP_NAME: &str = "SMS Desk";
pub const HOME_URL: &str = "https://messages.google.com/web/";
pub const ZOOM_STEPS: [f64; 9] = [0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75];

/// Runs inside every page the app shows. Reports "status|<2 inbox, 1 provisional, 0 signed out>|<address>" whenever
/// the conversation list appears or disappears, and "chats|<records>" with the conversations
/// the page lists (id, name, last message, time, unread), checking on page changes and every
/// 2 seconds. `window.__smsDeskHideList(true)` moves the page's own list out of view while
/// the app's combined list is showing (it keeps rendering, so it can still be read).
#[cfg_attr(not(windows), allow(dead_code))]
pub const STATUS_SCRIPT: &str = r#"(() => {
  if (window.top !== window) return;
  // The list is hidden from the start (the app says otherwise when the person asks for the
  // full page), so it never shows before the app gets a word in.
  let last = '', lastChats = '', lastAway = '', hideList = true, settled = false;
  // Tells the app the page's own list is dealt with (hidden, or nothing to hide), so it can
  // show the page without the list flashing up first.
  const settle = () => { if (!settled && window.ipc) { settled = true; window.ipc.postMessage('listready|'); } };
  const clean = s => (s || '').replace(/[\x1e\x1f\r\n]+/g, ' ').replace(/\s+/g, ' ').trim();
  const pick = (el, sels) => {
    for (const s of sels) { const n = el.querySelector(s); if (n && clean(n.textContent)) return clean(n.textContent); }
    return '';
  };
  const readChats = () => {
    const out = [], seen = new Set();
    document.querySelectorAll('a[href*="/conversations/"]').forEach(a => {
      const m = (a.getAttribute('href') || '').match(/\/conversations\/([A-Za-z0-9_-]+)/);
      if (!m || m[1] === 'new' || seen.has(m[1])) return;
      seen.add(m[1]);
      const item = a.closest('mws-conversation-list-item') || a;
      const lines = (item.innerText || '').split('\n').map(clean).filter(Boolean);
      const name = pick(item, ['[data-e2e-conversation-name]', '.name', 'h2', 'h3']) || lines[0] || '';
      const snippet = pick(item, ['mws-conversation-snippet', '[data-e2e-conversation-snippet]', '.snippet-text', '.snippet']) || lines[1] || '';
      const time = pick(item, ['mws-relative-timestamp', '[data-e2e-conversation-timestamp]', '.snippet-timestamp', 'time']) || '';
      const unread = /(^|\s)unread(\s|$)/i.test(item.className || '') || /(^|\s)unread(\s|$)/i.test(a.className || '') ||
        !!item.querySelector('.unread, [data-e2e-is-unread="true"]') || a.getAttribute('data-e2e-is-unread') === 'true';
      if (name) out.push([m[1], name, snippet, time, unread ? '1' : '0'].join('\x1f'));
    });
    return out.join('\x1e');
  };
  const applyHide = () => {
    let st = document.getElementById('sms-desk-style');
    if (!st) {
      st = document.createElement('style'); st.id = 'sms-desk-style';
      st.textContent = '[data-sms-desk-hidden]{position:absolute!important;left:-10000px!important;top:0!important;width:360px!important;}';
      (document.head || document.documentElement).appendChild(st);
    }
    const marked = document.querySelector('[data-sms-desk-hidden]');
    if (!hideList) { if (marked) marked.removeAttribute('data-sms-desk-hidden'); return; }
    const list = listRoot();
    if (!list || (marked && marked.contains(list))) return;
    if (marked) marked.removeAttribute('data-sms-desk-hidden');
    // The list's column: the widest box around the list that is still a side column (its
    // parent spans most of the page). Narrow layouts that show only the list are left alone.
    const vw = window.innerWidth || document.documentElement.clientWidth || 0;
    const narrow = e => { const w = e.getBoundingClientRect().width; return w > 0 && w < vw * 0.75; };
    let col = list;
    while (col.parentElement && col.parentElement !== document.body && narrow(col.parentElement)) col = col.parentElement;
    const w = col.getBoundingClientRect().width;
    if (w <= 0) return; // not laid out yet: try again on the next change
    // A narrow window where the list fills the page: nothing to hide.
    if (!narrow(col) || col.querySelector('mws-conversation-container, mws-messages-list, mws-message-compose')) return settle();
    col.setAttribute('data-sms-desk-hidden', '');
    settle();
  };
  const listRoot = () => {
    const l = document.querySelector('mws-conversations-list');
    if (l) return l;
    const as = convAnchors();
    if (!as.length) return null;
    let c = as[0];
    while (c && !as.every(a => c.contains(a))) c = c.parentElement;
    return c;
  };
  const convAnchors = () => [...document.querySelectorAll('a[href*="/conversations/"]')].filter(a => {
    const m = (a.getAttribute('href') || '').match(/\/conversations\/([A-Za-z0-9_-]+)/);
    return m && m[1] !== 'new';
  });
  const anchorFor = id => convAnchors().find(a => (a.getAttribute('href') || '').match(/\/conversations\/([A-Za-z0-9_-]+)/)[1] === id);
  window.__smsDeskHideList = h => { hideList = !!h; if (!hideList) settle(); try { applyHide(); } catch (e) {} };
  // Runs one entry of a conversation's own options menu (archive, mute...) and reports back
  // with 'action|ok|<act>|<menu text>' or 'action|fail|<act>|<why>'.
  const sleep = ms => new Promise(r => setTimeout(r, ms));
  const menuItems = () => [...document.querySelectorAll('[role="menuitem"], .mat-mdc-menu-item, .mat-menu-item')];
  // A menu entry's words without its icon (icons are words too, like 'archive').
  const itemText = m => {
    const c = m.cloneNode(true);
    c.querySelectorAll('mat-icon, .material-icons, .material-symbols-outlined, [aria-hidden="true"]').forEach(e => e.remove());
    return clean(c.textContent);
  };
  // What a button says it does (its label, tooltip or words).
  const btnLabel = b => clean(b.getAttribute('aria-label') || b.getAttribute('title') || b.getAttribute('data-tooltip') || itemText(b) || '');
  const PATS = { archive: /archive/i, block: /block|spam/i, trash: /delete|trash/i, mute: /mute|notification/i,
    unread: /mark as unread/i, read: /mark as read/i };
  const report = (state, act, text) => { if (window.ipc) window.ipc.postMessage('action|' + state + '|' + act + '|' + clean(text)); };
  const dialogs = () => [...document.querySelectorAll('mat-dialog-container, [role="dialog"], [role="alertdialog"]')];
  // Google's new-chat screen: its contacts are read out, searched and chosen from the app.
  const onNew = () => /\/conversations\/new\/?$/.test(location.pathname);
  const contactRows = () => [...document.querySelectorAll('mw-contact-row, mws-contact-row, [data-e2e-contact-row], mw-contact-selector-button, mws-contact-selector-button')]
    .filter(e => !e.parentElement.closest('mw-contact-row, mws-contact-row, [data-e2e-contact-row]'));
  const contactOf = row => {
    const lines = (row.innerText || '').split('\n').map(clean).filter(Boolean);
    const number = lines.find(l => /\d{3}|@/.test(l) && /^[+\d\s().\-]+$|@/.test(l)) || '';
    const name = pick(row, ['[data-e2e-contact-name]', '.contact-name', '.name', 'h3']) || lines.find(l => l !== number && l.length > 1) || number;
    return [name, number];
  };
  const searchBox = () => document.querySelector('mw-new-conversation-container input, mws-new-conversation-container input, mw-contact-chips-input input, mws-contact-chips-input input, input[data-e2e-contact-input]');
  const typeInto = (box, text) => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(box, text);
    box.dispatchEvent(new Event('input', { bubbles: true }));
  };
  let returnTo = '';
  window.__smsDeskContacts = query => {
    if (!window.ipc) return;
    if (!onNew()) {
      returnTo = convId();
      const link = document.querySelector('a[href*="/conversations/new"]');
      if (link) link.click(); else location.href = 'https://messages.google.com/web/conversations/new';
      return;
    }
    const box = searchBox();
    if (box && box.value !== query) return typeInto(box, query);
    window.ipc.postMessage('contacts|' + contactRows().map(r => contactOf(r).join('\x1f')).join('\x1e'));
  };
  // Chooses the person (checked again by name and number, so a redrawn list can't open the
  // wrong one), or a typed number, and reports the new chat's ID ('' when it didn't open).
  window.__smsDeskStartChat = async (name, number) => {
    const done = id => { if (window.ipc) window.ipc.postMessage('newchat|' + id); };
    const opened = async () => { for (let i = 0; i < 30; i++) { if (convId()) return true; await sleep(100); } return false; };
    try {
      let target;
      if (name) target = contactRows().find(r => { const c = contactOf(r); return c[0] === name && c[1] === number; });
      else {
        const box = searchBox();
        if (!box) return done('');
        if (box.value !== number) { typeInto(box, number); await sleep(500); }
        const digits = s => s.replace(/\D/g, '');
        target = contactRows().find(r => digits(contactOf(r)[1] || contactOf(r)[0]).endsWith(digits(number)));
        if (!target) for (const t of ['keydown', 'keypress', 'keyup'])
          box.dispatchEvent(new KeyboardEvent(t, { key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true }));
      }
      if (name && !target) return done('');
      const clickable = target && (target.querySelector('button, a, [role="button"], [role="option"]') || target);
      if (clickable) clickable.click();
      if (await opened()) return done(convId());
      // One real click, where the app can give one.
      if (clickable) {
        clickable.scrollIntoView({ block: 'nearest' });
        const r = clickable.getBoundingClientRect();
        window.ipc.postMessage('newclick|' + Math.round(r.left + r.width / 2) + ',' + Math.round(r.top + r.height / 2));
        if (await opened()) return done(convId());
      }
      done('');
    } catch (e) { done(''); }
  };
  // A new group: Google's "Start group" button, each person found again by name and number,
  // the name, then Next. Reports 'group|ok|<chat id>|<1 if the name was taken>' or
  // 'group|fail|<why>'. Nothing is sent to anyone.
  const chips = () => document.querySelectorAll('[data-e2e-input-contact] .contact-chip, mw-contact-chips-input .contact-chip').length;
  const realClick = el => {
    el.scrollIntoView({ block: 'nearest' });
    const r = el.getBoundingClientRect();
    window.ipc.postMessage('newclick|' + Math.round(r.left + r.width / 2) + ',' + Math.round(r.top + r.height / 2));
  };
  const until = async (test, n = 30) => { for (let i = 0; i < n; i++) { const v = test(); if (v) return v; await sleep(100); } return null; };
  window.__smsDeskStartGroup = async (people, groupName) => {
    const post = text => { if (window.ipc) window.ipc.postMessage('group|' + text); };
    const fail = why => post('fail|' + clean(why));
    try {
      if (!onNew()) return fail('the new chat screen is not open on the page');
      const start = [...document.querySelectorAll('button, a, [role="button"]')]
        .find(b => /(start|new|create) (a )?group/i.test(btnLabel(b) + ' ' + clean(b.textContent)));
      if (!start) return fail('the Start group button was not found');
      start.click();
      await sleep(400);
      const digits = s => s.replace(/\D/g, '');
      for (const [name, number] of people) {
        const box = searchBox();
        if (!box) return fail('the search box was not found');
        const before = chips();
        typeInto(box, number || name);
        const row = await until(() => contactRows().find(r => {
          const c = contactOf(r);
          return number ? digits(c[1] || c[0]).endsWith(digits(number)) && (!name || c[0] === name || !c[1]) : c[0] === name;
        }));
        const target = row && (row.querySelector('button, a, [role="button"], [role="option"]') || row);
        if (target) target.click();
        else if (!name && number) {
          for (const t of ['keydown', 'keypress', 'keyup'])
            box.dispatchEvent(new KeyboardEvent(t, { key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true }));
        } else return fail((name || number) + ' was not found on the page');
        if (!await until(() => chips() > before)) {
          // Only while the row is still there: choosing it twice would take the person out.
          if (target && target.isConnected && chips() === before) realClick(target);
          if (!await until(() => chips() > before)) return fail((name || number) + " couldn't be added");
        }
      }
      let named = false;
      if (groupName) {
        const field = await until(() => document.querySelector('input[data-e2e-group-name-input]'), 20);
        if (field) { typeInto(field, groupName); named = true; await sleep(200); }
      }
      const next = await until(() => document.querySelector('button[data-e2e-next-button]'));
      if (!next) return fail('the Next button was not found');
      // Once only: a second press could make a second group. The phone can be slow.
      next.click();
      if (!await until(() => convId(), 300)) return fail("the group didn't open; check your chats before trying again");
      post('ok|' + convId() + '|' + (named ? '1' : '0'));
    } catch (e) { fail(String((e && e.message) || e)); }
  };
  window.__smsDeskLeaveNew = () => {
    if (!onNew()) return;
    const back = returnTo && anchorFor(returnTo);
    if (back) back.click(); else history.back();
  };
  // The layout of the page for fixing the selectors above: names of tags, classes and
  // attributes only, never text or attribute values.
  window.__smsDeskDump = () => {
    const out = [];
    const walk = (e, depth) => {
      if (out.length > 1500 || depth > 30 || /^(SCRIPT|STYLE|SVG|PATH)$/i.test(e.tagName)) return;
      out.push(' '.repeat(depth) + e.tagName.toLowerCase() + ' [' + e.getAttributeNames().join(' ') + ']');
      for (const c of e.children) walk(c, depth + 1);
    };
    walk(document.body, 0);
    if (window.ipc) window.ipc.postMessage('dump|' + location.pathname.replace(/\/[A-Za-z0-9_-]{6,}$/, '/ID') + '\n' + out.join('\n'));
  };
  // Google lists archived chats in a box over the inbox. Its rows have a name, snippet and
  // time but no link or id, so a chat is opened or unarchived by finding its row again.
  // Why a reading failed, and how the page was built then: tag and attribute names and menu
  // words only, no names, numbers or messages.
  const archiveLayout = (why, menuWords) => {
    const out = ['why: ' + why, 'path: ' + location.pathname.replace(/\/(?=[A-Za-z_-]*\d)[A-Za-z0-9_-]{6,}/g, '/ID'),
      'menu: ' + menuWords, 'list items: ' + document.querySelectorAll('mws-conversation-list-item').length,
      'chat links: ' + convAnchors().length];
    let rows = 0;
    const walk = (e, depth) => {
      if (out.length > 1500 || depth > 30 || /^(SCRIPT|STYLE|SVG|PATH|MWS-MESSAGES-LIST)$/i.test(e.tagName)) return;
      const tag = e.tagName.toLowerCase();
      if (tag === 'mws-conversation-list-item' && ++rows > 2) return;
      out.push(' '.repeat(depth) + tag + ' [' + e.getAttributeNames().join(' ') + ']');
      for (const c of e.children) walk(c, depth + 1);
    };
    walk(document.body, 0);
    if (window.ipc) window.ipc.postMessage('archivelayout|' + out.join('\n'));
  };
  const archivedRows = () => [...document.querySelectorAll('[data-e2e-archived-conversation]')];
  const archivedBox = () => document.querySelector('[data-e2e-archived-conversations]');
  const rowPart = (row, sel) => clean(row.querySelector(sel)?.textContent);
  const rowName = row => rowPart(row, '[data-e2e-archived-conversation-name]');
  const rowTime = row => rowPart(row, 'mws-relative-timestamp');
  const closeArchived = () => {
    if (!archivedBox()) return;
    document.querySelector('.cdk-overlay-container, body')
      .dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', keyCode: 27, bubbles: true }));
    const backdrop = document.querySelector('.cdk-overlay-backdrop');
    if (archivedBox() && backdrop) backdrop.click();
  };
  // Opens the box and waits for its rows to settle. Returns why it couldn't, or ''.
  const openArchived = async words => {
    const find = () => [...document.querySelectorAll('[role="menuitem"], .mat-mdc-menu-item, .mat-menu-item, nav a, nav button')]
      .find(e => /^archived( conversations| messages)?$/i.test(itemText(e)));
    if (!archivedBox()) {
      let hit = find();
      if (!hit) {
        const menu = document.querySelector('[data-e2e-main-nav-menu], [data-e2e-branded-header-menu-button], button[aria-label*="main menu" i], mw-main-nav button, mws-header button[aria-label*="menu" i]');
        if (menu) menu.click();
        for (let i = 0; i < 30 && !hit; i++) { await sleep(100); hit = find(); }
        words.push(menuItems().map(itemText).join(' / ').slice(0, 300));
        if (!hit) return menu ? 'no Archived entry in the menu' : 'main menu not found';
      }
      hit.click();
    }
    // The rows come from the phone and can take several seconds. Go by the clock: a page out
    // of sight may have its timers slowed.
    let last = -1, stable = 0;
    const started = Date.now();
    while (Date.now() - started < 18000) {
      await sleep(150);
      if (!archivedBox()) continue;
      const n = archivedRows().length;
      stable = n === last ? stable + 1 : 0;
      last = n;
      if (n && stable >= 3) return '';
      // Empty only when it stays empty a long while.
      if (!n && Date.now() - started > 12000) return '';
    }
    return archivedBox() ? 'the list kept changing' : "Google's archived list didn't open";
  };
  let archiveBusy = false;
  const withArchived = async (kind, run) => {
    if (archiveBusy) return;
    archiveBusy = true;
    const words = [];
    const post = (state, rest) => { if (window.ipc) window.ipc.postMessage(kind + '|' + state + '|' + rest); };
    const fail = why => { archiveLayout(why, words.join(' / ')); post('fail', why); };
    try {
      const why = await openArchived(words);
      if (why) fail(why); else await run(post, fail);
    } catch (e) { fail(String((e && e.message) || e)); }
    closeArchived();
    archiveBusy = false;
  };
  window.__smsDeskArchived = () => withArchived('archivelist', async post => {
    // Kept for an empty answer too, in case the rows are there in some other form.
    if (!archivedRows().length) archiveLayout('empty', '');
    post('ok', archivedRows().map((row, i) => ['archived~' + i, rowName(row),
      rowPart(row, 'mws-conversation-snippet'), rowTime(row), '0'].join('\x1f')).join('\x1e'));
  });
  const matching = (name, time) => archivedRows().filter(row => rowName(row) === name && rowTime(row) === time);
  // Once unarchived, the chat is back in the inbox under an id: post it, so the app can open it.
  const inboxIds = () => new Set(convAnchors().map(a => a.getAttribute('href').match(/\/conversations\/([A-Za-z0-9_-]+)/)[1]));
  window.__smsDeskUnarchive = (name, time) => withArchived('archiveopen', async (post, fail) => {
    const count = matching(name, time).length;
    const button = count && matching(name, time)[0].querySelector('[data-e2e-unarchive-button]');
    if (!button) return fail('its Unarchive button was not found');
    const gone = async () => {
      for (let i = 0; i < 25; i++) {
        await sleep(100);
        if (matching(name, time).length < count) return true;
      }
      return false;
    };
    const before = inboxIds();
    button.click();
    if (!await gone()) {
      // One real click, where the app can give one.
      button.scrollIntoView({ block: 'nearest' });
      const r = button.getBoundingClientRect();
      window.ipc.postMessage('newclick|' + Math.round(r.left + r.width / 2) + ',' + Math.round(r.top + r.height / 2));
      if (!await gone()) return fail('Google did not unarchive it');
    }
    closeArchived();
    let id = '';
    for (let i = 0; i < 60 && !id; i++) {
      await sleep(150);
      const found = readChats().split('\x1e').map(rec => rec.split('\x1f'))
        .find(f => f[1] === name && !before.has(f[0]));
      if (found) id = found[0];
      // An older chat is further down than the page has loaded.
      else if (i % 8 === 7) { const a = convAnchors(); if (a.length) a[a.length - 1].scrollIntoView({ block: 'end' }); }
    }
    post('unarchived', id);
  });
  // Google's questions (Block & report...) are asked by the app: the dialog is read out as
  // 'dialog|<title>\x1e<text>\x1e<button>\x1f...\x1e<checkbox>\x1f<1|0>...' and answered here.
  let answer = null;
  window.__smsDeskAnswer = (choice, checked) => { if (answer) answer({ choice, checked }); };
  // Null when it holds something the app can't offer, so the page has to be shown.
  const readDialog = d => {
    if (d.querySelector('input:not([type="checkbox"]), textarea, select, mat-radio-button, [role="radio"]')) return null;
    const boxes = [...d.querySelectorAll('mat-checkbox, mat-slide-toggle, input[type="checkbox"], [role="checkbox"], [role="switch"]')]
      .filter((e, _, all) => !all.some(o => o !== e && o.contains(e)));
    const checks = boxes.map(host => {
      const input = host.matches('input, [role="checkbox"], [role="switch"]') ? host : host.querySelector('input, [role="checkbox"], [role="switch"]');
      const holder = host.closest('label') || (input && input.labels && input.labels[0]);
      const label = itemText(host) || (holder ? itemText(holder) : '') || btnLabel(input || host);
      return { input, holder, label, checked: !!input && (input.checked === true || input.getAttribute('aria-checked') === 'true') };
    });
    const buttons = [...d.querySelectorAll('button, [role="button"]')]
      .filter(b => !boxes.some(x => x.contains(b)))
      .map(el => ({ el, label: itemText(el) || btnLabel(el) })).filter(b => b.label);
    if (!buttons.length || buttons.length > 4 || checks.some(c => !c.input || !c.label)) return null;
    const head = d.querySelector('[mat-dialog-title], .mat-mdc-dialog-title, h1, h2, h3');
    const skip = [head, ...boxes, ...checks.map(c => c.holder), ...buttons.map(b => b.el)].filter(Boolean);
    const words = [];
    const walker = document.createTreeWalker(d, NodeFilter.SHOW_TEXT);
    for (let n = walker.nextNode(); n; n = walker.nextNode())
      if (!skip.some(e => e.contains(n)) && !n.parentElement.closest('mat-icon, style, [aria-hidden="true"]')) words.push(n.textContent);
    return { title: head ? itemText(head) : '', text: clean(words.join(' ')), buttons, checks };
  };
  const closed = async (d, tries) => {
    for (let i = 0; i < tries && d.isConnected; i++) await sleep(100);
    return !d.isConnected;
  };
  // Tag and attribute names only: no names, numbers or messages.
  const dialogLayout = d => {
    const out = [d, ...d.querySelectorAll('*')].slice(0, 300).map(e => e.tagName.toLowerCase() + ' [' + e.getAttributeNames().join(' ') + ']');
    if (window.ipc) window.ipc.postMessage('dialoglayout|' + out.join('\n'));
  };
  // Puts one dialog's question to the person and carries out their answer. Returns 'cancelled',
  // 'answered', or 'page' when it has to be answered on Google's own page instead.
  const relay = async d => {
    let q = null;
    for (let i = 0; i < 15 && !(q = readDialog(d)); i++) await sleep(100);
    if (!q) return 'page';
    window.ipc.postMessage('dialog|' + [q.title, q.text, q.buttons.map(b => b.label).join('\x1f'),
      ...q.checks.map(c => c.label + '\x1f' + (c.checked ? '1' : '0'))].map(s => s.replace(/[\x1e\r\n]/g, ' ')).join('\x1e'));
    const given = await new Promise(resolve => {
      const watch = setInterval(() => { if (!d.isConnected) { clearInterval(watch); resolve(null); } }, 200);
      answer = a => { clearInterval(watch); resolve(a); };
    });
    answer = null;
    if (!given) return 'answered';
    const cancel = given.choice < 0 || /^(cancel|no|close|not now)$/i.test(q.buttons[given.choice]?.label || '');
    if (!cancel) q.checks.forEach((c, i) => {
      const now = c.input.checked === true || c.input.getAttribute('aria-checked') === 'true';
      if (now !== !!given.checked[i]) c.input.click();
    });
    const button = given.choice < 0
      ? q.buttons.find(b => /^(cancel|no|close|not now)$/i.test(b.label))?.el
      : q.buttons[given.choice]?.el;
    if (button) button.click();
    else {
      d.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', keyCode: 27, bubbles: true }));
      const bd = document.querySelector('.cdk-overlay-backdrop'); if (bd) bd.click();
    }
    if (!await closed(d, 20)) {
      if (!button) return 'page';
      // One real click, where the app can give one.
      button.scrollIntoView({ block: 'nearest' });
      const r = button.getBoundingClientRect();
      window.ipc.postMessage('newclick|' + Math.round(r.left + r.width / 2) + ',' + Math.round(r.top + r.height / 2));
      if (!await closed(d, 20)) return 'page';
    }
    return cancel ? 'cancelled' : 'answered';
  };
  window.__smsDeskAction = async (id, act) => {
    const post = (ok, text) => report(ok ? 'ok' : 'fail', act, text);
    try {
      const pat = PATS[act];
      if (!pat) return post(false, 'unknown action');
      const a = anchorFor(id);
      if (!a) return post(false, 'the chat is not on the page right now');
      const item = a.closest('mws-conversation-list-item') || a.parentElement || a;
      for (const t of ['pointerover', 'pointerenter', 'mouseover', 'mouseenter', 'mousemove'])
        item.dispatchEvent(new MouseEvent(t, { bubbles: !t.endsWith('enter'), view: window }));
      await sleep(150);
      let btn = null;
      for (const s of ['button[aria-label*="option" i]', 'button[aria-label*="more" i]', 'button[aria-haspopup]',
                       '[data-e2e-conversation-options] button', 'button.menu-button']) {
        btn = item.querySelector(s); if (btn) break;
      }
      if (!btn) { const all = item.querySelectorAll('button'); btn = all.length ? all[all.length - 1] : null; }
      if (btn) btn.click();
      else a.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, view: window }));
      let hit = null, seenAny = false;
      for (let i = 0; i < 30 && !hit; i++) {
        await sleep(80);
        const items = menuItems();
        seenAny = seenAny || items.length > 0;
        hit = items.find(m => pat.test(itemText(m)) && !m.disabled && m.getAttribute('aria-disabled') !== 'true');
      }
      if (!hit) {
        document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', keyCode: 27, bubbles: true }));
        const bd = document.querySelector('.cdk-overlay-backdrop'); if (bd) bd.click();
        return post(false, seenAny ? 'its menu has no such option' : "its menu didn't open");
      }
      const label = itemText(hit);
      const before = new Set(dialogs());
      hit.click();
      // Google may ask first: the app shows the page until that question is gone.
      let asked = null;
      for (let i = 0; i < 20 && !asked; i++) { await sleep(75); asked = dialogs().find(d => !before.has(d)); }
      // Archiving, blocking and deleting are believed only once the chat leaves the list.
      const removes = act === 'archive' || act === 'block' || act === 'trash';
      const gone = async () => {
        for (let i = 0; i < 40; i++) { if (!anchorFor(id)) return true; await sleep(100); }
        return false;
      };
      if (!asked) {
        if (removes && !(await gone())) return post(false, 'Google did not act on it');
        return post(true, label);
      }
      // One question, or a few in a row.
      for (let step = 0; asked && step < 3; step++) {
        const outcome = await relay(asked);
        if (outcome === 'page') {
          dialogLayout(asked);
          report('ask', act, label);
          while (asked.isConnected) await sleep(200);
        } else if (outcome === 'cancelled') return report('cancelled', act, label);
        before.add(asked);
        asked = null;
        for (let i = 0; i < 8 && !asked; i++) { await sleep(75); asked = dialogs().find(d => !before.has(d) && d.isConnected); }
      }
      report(!removes || await gone() ? 'done' : 'kept', act, label);
    } catch (e) { post(false, String((e && e.message) || e)); }
  };
  // The open conversation, for the app's own chat screen: 'msgs|<id>|<1 when its message list
  // was found>|<records>' with fields kind (m message, d date line), sent (1/0), sender, text,
  // time and media, the latest 150. Sent or received comes from the page's own mark when it
  // has one, otherwise from which side of the list the bubble sits on.
  let lastConv = '';
  const convId = () => {
    const m = location.pathname.match(/\/conversations\/([A-Za-z0-9_-]+)/);
    return m && m[1] !== 'new' ? m[1] : '';
  };
  const keep = s => (s || '').replace(/[\x1e\x1f\r]/g, '').replace(/[ \t]+/g, ' ').replace(/\n{3,}/g, '\n\n').trim();
  const msgList = () => document.querySelector('mws-messages-list, mws-message-list') ||
    document.querySelector('mws-conversation-container [role="log"], mws-conversation-container cdk-virtual-scroll-viewport') ||
    document.querySelector('mws-message-wrapper')?.parentElement || document.querySelector('[role="log"]');
  const TIME = /\b(\d{1,2}:\d{2}\s?(?:[AaPp]\.?\s?[Mm]\.?)?)/;
  // Use only pixels already displayed by Messages. A cross-origin canvas can
  // refuse readback, in which case the normal Open in Messages link remains.
  // Google can render an entire message as an image with an accessible emoji label.
  const emojiLabel = el => {
    const label = clean(el.getAttribute('alt') || el.getAttribute('aria-label') || el.getAttribute('data-emoji'));
    return /\p{Extended_Pictographic}|\p{Regional_Indicator}/u.test(label) && !/[a-z0-9 ]/i.test(label) ? label : '';
  };
  const messageText = (el, wrapper, quote) => {
    const icons = [...(el || wrapper).querySelectorAll('img, [role="img"], [data-emoji], mws-emoji')]
      .filter(i => !quote?.contains(i) && !i.closest('mws-avatar, mws-image-message-part, mws-image-part, [class*="reaction"], button') && emojiLabel(i));
    if (!icons.length) return el ? keep(el.innerText || el.textContent || emojiLabel(el)) : '';
    if (!el) return icons.map(emojiLabel).join('');
    // Preserve surrounding text and line breaks without touching Google's live nodes.
    const copy = el.cloneNode(true);
    for (const i of copy.querySelectorAll('img, [role="img"], [data-emoji], mws-emoji')) {
      if (emojiLabel(i)) i.replaceWith(emojiLabel(i));
    }
    for (const br of copy.querySelectorAll('br')) br.replaceWith('\n');
    return keep(copy.textContent);
  };
  const thumbs = new WeakMap();
  const photosOf = (w, quote) => {
    const result = [];
    const images = w.querySelectorAll('mws-image-message-part img, mws-image-part img, img[src^="blob:"], img[src^="data:image/"], img[src*="googleusercontent"]');
    for (const img of images) {
      if (result.length >= 8) break;
      if (emojiLabel(img) || (quote && quote.contains(img)) || img.closest('mws-avatar, mws-contact-avatar, [class*="avatar"], mws-link-preview, mws-video-message-part, mws-sticker-message-part')) continue;
      if (!img.complete || !img.naturalWidth || !img.naturalHeight) continue;
      const src = img.currentSrc || img.src;
      let cached = thumbs.get(img);
      if (!cached || cached.src !== src) {
        cached = {src, data: ''};
        try {
          const canvas = document.createElement('canvas');
          const scale = Math.min(1, 480 / Math.max(img.naturalWidth, img.naturalHeight));
          canvas.width = Math.max(1, Math.round(img.naturalWidth * scale));
          canvas.height = Math.max(1, Math.round(img.naturalHeight * scale));
          canvas.getContext('2d').drawImage(img, 0, 0, canvas.width, canvas.height);
          const data = canvas.toDataURL('image/jpeg', 0.84).split(',')[1];
          if (data && data.length <= 262144) cached.data = data;
        } catch (_) {}
        thumbs.set(img, cached);
      }
      if (cached.data) result.push(cached.data);
    }
    return result;
  };
  // The picture behind a thumbnail the app was sent, at the size the page has it.
  window.__smsDeskFullPhoto = (key, token) => {
    const list = msgList();
    const img = list && [...list.querySelectorAll('img')].find(i => thumbs.get(i)?.data === key);
    if (!img || !img.complete) return;
    try {
      const canvas = document.createElement('canvas');
      const scale = Math.min(1, 4096 / Math.max(img.naturalWidth, img.naturalHeight));
      canvas.width = Math.max(1, Math.round(img.naturalWidth * scale));
      canvas.height = Math.max(1, Math.round(img.naturalHeight * scale));
      canvas.getContext('2d').drawImage(img, 0, 0, canvas.width, canvas.height);
      const data = canvas.toDataURL('image/jpeg', 0.92).split(',')[1];
      if (data && data.length <= 8388608) window.ipc.postMessage('full|' + token + '|' + data);
    } catch (_) {}
  };
  const mediaOf = (w, quote) => {
    if ([...w.querySelectorAll('mws-image-message-part, mws-image-part, img[src^="blob:"], img[src*="googleusercontent"]')]
        .some(e => !emojiLabel(e) && !(quote && quote.contains(e)) && !e.closest('mws-avatar, mws-contact-avatar, [class*="avatar"], mws-link-preview, mws-video-message-part, mws-sticker-message-part'))) return 'Photo';
    if (w.querySelector('mws-video-message-part, video')) return 'Video';
    if (w.querySelector('mws-audio-message-part, audio')) return 'Voice message';
    if (w.querySelector('mws-attachment-message-part, mws-file-message-part, [data-e2e-attachment]')) return 'Attachment';
    return '';
  };
  const quoteEl = w => w.querySelector('mws-reply-message-part, mws-message-reply, mws-reply-preview, ' +
    '[data-e2e-reply-preview], [class*="reply-preview"], [class*="quoted-message"], [class*="reply-message"]');
  // How the page names a message, so a reply can find it again after more arrive.
  // The status Messages shows under a sent message: p sending, s sent, d delivered, r read.
  // It shows one on only some messages. An SMS says "SMS" or "MMS" in place of the sent icon.
  const statusOf = w => {
    const el = w.querySelector('mws-message-status');
    if (!el) return '';
    const has = name => !!el.querySelector('[data-e2e-' + name + '-status-icon]');
    const words = el.textContent || '';
    if (has('read') || /\bread\b/i.test(words)) return 'r';
    if (has('delivered')) return 'd';
    if (has('sent') || /\b[SM]MS\b/.test(words)) return 's';
    return has('sending') ? 'p' : '';
  };
  const msgKey = w => {
    const inner = w.querySelector('[data-e2e-message-id], [msg-id], [data-message-id]');
    const k = w.getAttribute('msg-id') || w.getAttribute('data-message-id') || w.getAttribute('data-e2e-message-id') ||
      (inner && (inner.getAttribute('data-e2e-message-id') || inner.getAttribute('msg-id') || inner.getAttribute('data-message-id'))) ||
      w.id || '';
    return k.replace(/[^A-Za-z0-9_:.-]/g, '').slice(0, 100);
  };
  const wrappers = () => { const l = msgList(); return l ? [...l.querySelectorAll('mws-message-wrapper')] : []; };
  // The reactions on a message, as 'emoji=count,...'. Google animates its usual reactions, so
  // their badges hold no emoji: the page's screen-reader text names them ("Ann reacted with like.").
  const REACTION_WORDS = { like: '\u{1F44D}', love: '\u2764\uFE0F', laugh: '\u{1F602}', surprised: '\u{1F62E}',
    sad: '\u{1F622}', angry: '\u{1F621}', dislike: '\u{1F44E}', questioning: '\u{1F914}' };
  const pictograph = s => /^[^a-z0-9 ,=]*\p{Extended_Pictographic}[^a-z0-9 ,=]*$/iu.test(s || '') ? s : '';
  const reactionsOf = w => {
    const badges = [...w.querySelectorAll('mw-message-reactions-display [data-e2e-reaction]')];
    if (!badges.length) return '';
    const said = [...new Set([w, ...w.querySelectorAll('[aria-label]')].map(e => e.getAttribute('aria-label') || ''))].join(' ');
    const words = [...said.matchAll(/ reacted with ([^.]{1,16})\./g)].map(m => m[1].trim());
    return badges.map((b, i) => {
      const e = b.querySelector('[data-e2e-reaction-emoji]');
      const shown = e ? pictograph(clean(e.textContent)) || pictograph(e.querySelector('img')?.getAttribute('alt')) : '';
      const emoji = shown || REACTION_WORDS[words[i]] || pictograph(words[i]) || '\u2754';
      const count = parseInt(b.querySelector('.msg-reactions-badge-count')?.textContent, 10) || 1;
      return emoji + '=' + count;
    }).join(',');
  };
  const readConv = () => {
    const id = convId();
    if (!id) return '';
    const list = msgList();
    if (!list) return id + '|0|';
    const lr = list.getBoundingClientRect();
    const mid = lr.left + lr.width / 2;
    const out = [];
    let remaining = 32;
    [...list.querySelectorAll('mws-message-wrapper, mws-tombstone-message-wrapper')].slice(-150).reverse().forEach(w => {
      if (w.tagName.toLowerCase() === 'mws-tombstone-message-wrapper') {
        const t = clean(w.innerText);
        if (t) out.push(['d', '0', '', t, '', ''].join('\x1f'));
        return;
      }
      // A reply shows the message it answers in a small box; read that apart from the text.
      const qEl = quoteEl(w);
      const textEl = [...w.querySelectorAll('.text-msg-content, .text-msg, mws-text-message-part, [data-e2e-text-message-content]')]
        .find(e => !qEl || !qEl.contains(e));
      let text = messageText(textEl, w, qEl);
      const quote = qEl ? clean(qEl.innerText).slice(0, 300) : '';
      const photos = remaining ? photosOf(w, qEl).slice(0, remaining) : [];
      remaining -= photos.length;
      const media = photos.length ? 'Photo' : mediaOf(w, qEl);
      // A file has no message text; show what the page says about it (its name and size).
      if (media === 'Attachment' && !text) {
        const part = w.querySelector('mws-attachment-message-part, mws-file-message-part, [data-e2e-attachment]');
        text = keep(part?.innerText).slice(0, 200);
      }
      let outgoing;
      const attr = w.getAttribute('is-outgoing');
      if (attr === 'true' || attr === 'false') outgoing = attr === 'true';
      else if (/(^|\s)outgoing(\s|$)/i.test(w.className || '') || w.querySelector('.outgoing')) outgoing = true;
      else if (/(^|\s)incoming(\s|$)/i.test(w.className || '') || w.querySelector('.incoming')) outgoing = false;
      else {
        const b = (textEl || w.querySelector('mws-message-part-content') || w).getBoundingClientRect();
        outgoing = b.width > 0 && b.left + b.width / 2 > mid;
      }
      const sender = outgoing ? '' : pick(w, ['.participant-display-name-text', '.sender-name', '[data-e2e-sender-name]', 'mws-message-sender', '[class*="sender-name"]']);
      let time = pick(w, ['mws-relative-timestamp', '.timestamp', '[data-e2e-message-timestamp]']);
      if (!time) {
        for (const e of [w, ...w.querySelectorAll('[aria-label]')]) {
          const m = (e.getAttribute('aria-label') || '').match(TIME);
          if (m) { time = m[1]; break; }
        }
      }
      if (!text && !media) {
        const body = w.querySelector('mws-message-part-content');
        text = keep(body?.innerText || w.innerText);
        if (text === clean(time)) text = '';
      }
      if (!text && !media) return;
      out.push(['m', outgoing ? '1' + statusOf(w) : '0', sender, text, clean(time), media, quote, msgKey(w), reactionsOf(w), ...photos].join('\x1f'));
    });
    return id + '|1|' + out.reverse().join('\x1e');
  };
  // On navigation the virtual list may be mounted before it has measured its
  // viewport. Prompt a layout and a history read even if no new SMS arrives.
  let historyId = '', attempts = 0, retry = 0;
  const reportConv = () => {
    try {
      const c = readConv();
      if (c && c !== lastConv && window.ipc) { lastConv = c; window.ipc.postMessage('msgs|' + c); }
      if (!c) lastConv = '';
      const id = convId();
      if (historyId !== id) {
        clearTimeout(retry);
        retry = attempts = 0;
        historyId = id;
      }
      if (!id || /(?:\|1\||\x1e)m\x1f/.test(c)) {
        clearTimeout(retry);
        retry = 0;
      } else if (!retry && attempts < 5) {
        retry = setTimeout(() => {
          retry = 0;
          if (convId() !== id) return;
          if (!wrappers().length) {
            window.dispatchEvent(new Event('resize'));
            window.__smsDeskOlder();
          }
          check();
          reportConv();
        }, [150, 350, 750, 1500, 3000][attempts++]);
      }
    } catch (e) {}
  };
  let convPending = false;
  const soonConv = () => { if (!convPending) { convPending = true; setTimeout(() => { convPending = false; reportConv(); }, 80); } };
  // Scrolls the page's message list to its top so Google loads earlier messages.
  window.__smsDeskOlder = () => {
    const list = msgList();
    if (!list) return;
    const scrolls = e => { const st = getComputedStyle(e); return e.scrollHeight > e.clientHeight + 20 && /(auto|scroll)/.test(st.overflowY); };
    let s = list;
    while (s && s !== document.body && !scrolls(s)) s = s.parentElement;
    if (!s || s === document.body) s = [...list.querySelectorAll('*')].find(scrolls);
    // Empty/short lists may have no overflow yet. scrollTop = 0 alone
    // produces no event when the view is already at the start.
    s = s || list.querySelector('cdk-virtual-scroll-viewport, [role="log"]') || list;
    s.scrollTop = 0;
    s.dispatchEvent(new Event('scroll'));
    soonConv();
  };
  window.__smsDeskRefresh = id => {
    if (convId() !== id) return;
    lastConv = '';
    attempts = 0;
    check();
    reportConv();
  };
  // The page's message box, its text, and its own Send buttons.
  const composeBox = () => document.querySelector('mws-message-compose textarea, textarea[data-e2e-message-input-box], ' +
    'mws-autosize-textarea textarea, mws-message-compose [contenteditable="true"], [contenteditable="true"][role="textbox"]') ||
    document.querySelector('textarea');
  const boxText = b => b.tagName === 'TEXTAREA' ? b.value : (b.innerText || b.textContent || '');
  const normText = s => clean((s || '').replace(/ /g, ' '));
  const boxKind = b => clean(b.getAttribute('placeholder') || b.getAttribute('aria-label') || '').slice(0, 30);
  // Only the message box's own Send: inside the compose area first, then buttons named just
  // "Send ..." that are on screen (never "Send feedback" and the like in hidden menus).
  const findSendButtons = box => {
    const compose = box.closest('mws-message-compose') || box.closest('form') ||
      (box.parentElement && box.parentElement.parentElement && box.parentElement.parentElement.parentElement) || document.body;
    const shown = b => { const r = b.getBoundingClientRect(); return r.width > 0 && r.height > 0 && !b.closest('[hidden], [aria-hidden="true"]'); };
    const usable = b => !b.disabled && b.getAttribute('aria-disabled') !== 'true' && shown(b) &&
      !/feedback|attach|emoji|gif|sticker|voice|record|photo|image|media|more|option|schedule|cancel|close/i.test(btnLabel(b));
    return [...new Set([
      ...compose.querySelectorAll('mws-message-send-button button, button[data-e2e-send-text-button]'),
      ...document.querySelectorAll('mws-message-send-button button, button[data-e2e-send-text-button]'),
      ...[...compose.querySelectorAll('button, [role="button"]')].filter(b => /\bsend\b/i.test(btnLabel(b))),
      ...[...document.querySelectorAll('button')].filter(b => /^\s*send\b(?!.*feedback)/i.test(btnLabel(b))),
    ])].filter(usable);
  };
  // Never send a caption by itself or include an attachment left in a page draft.
  // Scope a preview to Google's composer. A decorative icon, a quote or
  // a link thumbnail is not evidence that an attachment is ready to send.
  // Messages wraps the thumbnail in a button. Detect the attachment item
  // itself, including while uploading, but never count an empty carousel.
  const photoDraft = root => [...root.querySelectorAll(
    'mws-attachments-list mws-attachment-item, mws-attachments-list [data-e2e-attachment-remove-button], ' +
    'mws-attachment-preview, mws-attachment-chip, mws-image-preview, mws-media-preview, ' +
    'mws-attachment, mws-media-attachment, [data-e2e-attachment-preview], [data-e2e-attachment]:not(button), ' +
    '[class*="attachment-preview"], [class*="media-preview"], img[src^="blob:"], img[src^="data:image/"], ' +
    '[style*="background-image"][style*="blob:"], button[aria-label*="remove attachment" i]'
  )].find(e => !e.closest('mws-link-preview, mws-reply-preview, [class*="reply-preview"], [hidden], [aria-hidden="true"]') &&
    (e.tagName !== 'IMG' || (!e.closest('button') && e.naturalWidth > 0)) &&
    (e.getClientRects().length || e.childElementCount || e.tagName.startsWith('MWS-')));
  const draftRoot = box => box && (box.closest('mws-message-compose, mws-message-composer, mws-compose-message, [data-e2e-message-compose]') ||
    box.closest('form') || box.closest('mws-autosize-textarea')?.parentElement?.parentElement);
  const hasPhotoDraft = box => {
    const root = draftRoot(box);
    return root && (photoDraft(root) || [...root.querySelectorAll('input[type=file]')].some(i => i.files.length));
  };
  const photoPicker = root => [...root.querySelectorAll('input[type=file]')].find(i =>
    !i.disabled && !i.capture && (!i.accept || /image\/(png|\*)|\.png/i.test(i.accept)));
  const draftText = box => {
    const text = normText(boxText(box));
    return box.tagName !== 'TEXTAREA' && text === normText(box.getAttribute('placeholder')) ? '' : text;
  };
  // WebView2 can populate a real file input with trusted input/change events.
  // Return the element itself so a navigation invalidates the browser handle.
  window.__smsDeskPhotoInput = id => {
    const box = composeBox(), root = draftRoot(box);
    if (location.origin !== 'https://messages.google.com' || convId() !== id || !root ||
        hasPhotoDraft(box) || draftText(box)) return null;
    return photoPicker(root) || null;
  };
  const photoBusy = root => root.querySelector('[aria-busy="true"], [role=progressbar], ' +
    'mws-attachment-item .thumbnail-progress-spinner, mws-attachment-item .file-progress-spinner');
  // Inline and floating Send buttons can coexist. Only use a visible button
  // whose centre actually hits it, never the attachment or a covering dialog.
  const photoTarget = root => {
    for (const button of root.querySelectorAll('button[data-e2e-send-text-button], mws-message-send-button button')) {
      if (button.disabled || button.closest('[hidden], [aria-hidden="true"], [aria-disabled="true"]')) continue;
      const r = button.getBoundingClientRect();
      if (!r.width || !r.height) continue;
      const x = Math.floor(r.left + r.width / 2), y = Math.floor(r.top + r.height / 2);
      if (button.contains(document.elementFromPoint(x, y))) return {button, x, y};
    }
    return null;
  };
  let pendingPhoto = null;
  window.__smsDeskPhotoResult = async token => {
    const pending = pendingPhoto;
    if (!pending || pending.token !== token) return 'missing';
    pendingPhoto = null;
    pending.cancel();
    if (!pending.clicked) return 'missed';
    const result = await pending.confirm();
    if (result === 'sent') window.ipc.postMessage('photo|' + token + '|ok|');
    return result;
  };
  window.__smsDeskPhoto = async (id, caption, data, reply, token, nativeClick = false) => {
    const post = (ok, why = '') => window.ipc.postMessage('photo|' + token + '|' + (ok ? 'ok' : 'fail') + '|' + why);
    const checkPage = "Check the draft in Google's page before retrying.";
    try {
      if (convId() !== id) return post(false, 'The chat changed.');
      if (reply && await window.__smsDeskReplyOpen(id, ...reply) !== 'ok')
        return post(false, 'Could not open Reply. Cancel the quote to send without it.');
      const current = () => location.origin === 'https://messages.google.com' && convId() === id && draftRoot(composeBox());
      let box = composeBox(), root = current();
      if (!root) return post(false, 'Google’s message box is unavailable. Open the chat in Google’s page.');
      if (data !== null) {
        if (hasPhotoDraft(box) || draftText(box)) return post(false, 'Google already has a draft. Check it in Google’s page.');
        const file = new File([Uint8Array.from(atob(data), c => c.charCodeAt(0))], 'clipboard.png', {type:'image/png'});
        const transfer = new DataTransfer();
        transfer.items.add(file);
        box.focus();
        const input = photoPicker(root);
        if (input) {
          input.files = transfer.files;
          input.dispatchEvent(new Event('input', {bubbles:true, composed:true}));
          input.dispatchEvent(new Event('change', {bubbles:true}));
        } else {
          box.dispatchEvent(new ClipboardEvent('paste', {clipboardData:transfer, bubbles:true, composed:true, cancelable:true}));
        }
      }
      for (let n = 0; n < 80; n++) {
        root = current();
        if (!root || photoDraft(root)) break;
        await sleep(100);
      }
      root = current();
      if (!root || !photoDraft(root)) return post(false, 'No attachment detected. Open Google’s page to check the draft before retrying.');
      box = composeBox();
      if (draftText(box)) return post(false, checkPage);
      if (caption) {
        box.focus();
        document.execCommand('insertText', false, caption);
        if (box.tagName === 'TEXTAREA' && !box.value) {
          box.value = caption;
          box.dispatchEvent(new Event('input', {bubbles:true}));
        }
      }
      for (let n = 0; n < 100; n++) {
        await sleep(100);
        root = current();
        if (!root || !photoDraft(root)) return post(false, checkPage);
        box = composeBox();
        if (photoBusy(root) || draftText(box) !== normText(caption)) continue;
        const confirm = async () => {
          for (let j = 0; j < 100 && current(); j++) {
            await sleep(100);
            const draft = current();
            if (draft && !photoDraft(draft) && !draftText(composeBox())) return 'sent';
          }
          return 'unconfirmed';
        };
        const target = photoTarget(root);
        if (nativeClick || (window.__grapevineLinuxClick && target?.button.closest('mw-message-send-button'))) {
          if (!target) continue;
          const {button, x, y} = target;
          const attachment = photoDraft(root);
          // Validate again at the actual click in case the page changed
          // between returning the coordinates and WebView2 dispatching input.
          const guard = event => {
            if (!event.isTrusted) return;
            if (current() !== root || !button.contains(event.target) || photoDraft(root) !== attachment ||
                photoBusy(root) || draftText(composeBox()) !== normText(caption)) {
              event.preventDefault();
              event.stopImmediatePropagation();
            } else {
              pending.clicked = true;
            }
            pending.cancel();
          };
          const pending = {token, confirm, clicked:false, cancel:() => window.removeEventListener('click', guard, true)};
          if (pendingPhoto) pendingPhoto.cancel();
          pendingPhoto = pending;
          window.addEventListener('click', guard, true);
          setTimeout(pending.cancel, 2000);
          if (!window.__grapevineNativeClick && !(window.__grapevineLinuxClick && target.button.closest('mw-message-send-button')))
            return 'at:' + x + ',' + y;
          window.ipc.postMessage('click|' + x + ',' + y);
          for (let k = 0; k < 15 && !pending.clicked; k++) await sleep(100);
          const result = await window.__smsDeskPhotoResult(token);
          if (result !== 'sent') post(false, result === 'missed' ? "The Send button moved. " + checkPage : 'Send unconfirmed. ' + checkPage);
          return;
        }
        const button = target?.button || findSendButtons(box).find(b => root.contains(b));
        if (!button) continue;
        button.click();
        if (await confirm() === 'sent') return post(true);
        return post(false, 'Send unconfirmed. Check the conversation before retrying.');
      }
      post(false, checkPage);
    } catch (_) { post(false, checkPage); }
  };
  // Real typing: the app types and presses keys through the browser's own input (as a person
  // would), and these only find, focus and check things on the page. They never change the
  // text, and they report no message text back.
  window.__smsDeskPrepare = async id => {
    if (convId() !== id) return 'fail:the chat is not open on the page';
    const box = composeBox();
    if (!box) return 'fail:the message box was not found';
    if (hasPhotoDraft(box)) return 'fail:check the attachment in the Google draft first';
    box.scrollIntoView({ block: 'nearest' });
    box.focus();
    // Everything in the box is selected, so the typing replaces any leftover draft.
    if (box.tagName === 'TEXTAREA') box.select();
    else { const r = document.createRange(); r.selectNodeContents(box); const s = window.getSelection(); s.removeAllRanges(); s.addRange(r); }
    await sleep(40);
    const a = document.activeElement;
    if (!a || !(a === box || box.contains(a) || (a.isContentEditable && a.contains(box))))
      return 'fail:the page\'s message box would not take the typing';
    window.__smsDeskSeen = new Set(wrappers());
    return 'ok';
  };
  // After the typing: 'ok' when the box holds exactly the text, 'empty' when nothing arrived,
  // else 'other:<length held>/<length typed>'.
  window.__smsDeskTyped = async text => {
    await sleep(150);
    const box = composeBox();
    if (!box) return 'empty';
    const got = normText(boxText(box)), want = normText(text);
    if (got === want) return 'ok';
    if (!got || got === normText(boxKind(box))) return 'empty';
    return 'other:' + got.length + '/' + want.length;
  };
  // 'sent' once the text has left the box or shows in the conversation, else 'waiting'.
  window.__smsDeskWaitSent = async (text, ms) => {
    const want = normText(text).slice(0, 30), head = clean(text).slice(0, 40);
    const seen = window.__smsDeskSeen || new Set();
    const sent = () => {
      const b = composeBox();
      if (!b || !normText(boxText(b)).includes(want)) return true;
      return wrappers().slice(-6).some(w => !seen.has(w) && w.getAttribute('is-outgoing') !== 'false' && clean(w.innerText).includes(head));
    };
    for (let t = 0; t <= ms; t += 150) { if (sent()) return 'sent'; await sleep(150); }
    return 'waiting';
  };
  // Where the box's Send button is, for a real click: 'at:<x>,<y>:<its label>', or 'none:<box kind>'.
  window.__smsDeskSendAt = async () => {
    const box = composeBox();
    if (!box) return 'none:';
    const b = findSendButtons(box)[0];
    if (!b) return 'none:' + boxKind(box);
    b.scrollIntoView({ block: 'nearest' });
    await sleep(60);
    const r = b.getBoundingClientRect();
    return 'at:' + Math.round(r.left + r.width / 2) + ',' + Math.round(r.top + r.height / 2) + ':' + btnLabel(b).slice(0, 30) +
      ':' + boxKind(box);
  };
  // Sends a text through the page's own message box, then reports 'send|ok|' or
  // 'send|fail|<why>'.
  window.__smsDeskSend = async (id, text) => {
    const post = (ok, why) => { if (window.ipc) window.ipc.postMessage('send|' + (ok ? 'ok' : 'fail') + '|' + clean(why || '')); };
    try {
      if (convId() !== id) return post(false, 'the chat is not open on the page');
      const box = document.querySelector('mws-message-compose textarea, textarea[data-e2e-message-input-box], ' +
        'mws-autosize-textarea textarea, mws-message-compose [contenteditable="true"], [contenteditable="true"][role="textbox"]') ||
        document.querySelector('textarea');
      if (!box) return post(false, 'the message box was not found');
      if (hasPhotoDraft(box)) return post(false, 'check the attachment in the Google draft first');
      const isArea = box.tagName === 'TEXTAREA';
      const current = () => isArea ? box.value : (box.innerText || box.textContent || '');
      const norm = s => clean((s || '').replace(/ /g, ' '));
      const want = norm(text);
      const has = () => norm(current()).includes(want);
      let putBy = 'typing';
      box.focus();
      if (isArea) {
        box.select();
        let put = false;
        try { put = document.execCommand('insertText', false, text); } catch (e) {}
        if (!put || norm(box.value) !== want) {
          Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set.call(box, text);
          box.dispatchEvent(new Event('input', { bubbles: true }));
        }
      } else {
        // A rich editor keeps its own copy of the text and ignores changes made straight to the
        // page, so the text goes in as a paste would, else as typing would. Its contents are
        // never overwritten (that leaves the editor thinking it's empty, so Send does nothing).
        const selectAll = () => {
          box.focus();
          const r = document.createRange(); r.selectNodeContents(box);
          const s = window.getSelection(); s.removeAllRanges(); s.addRange(r);
        };
        const ways = [
          () => { const dt = new DataTransfer(); dt.setData('text/plain', text);
            box.dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true })); },
          () => { try { document.execCommand('insertText', false, text); } catch (e) {} },
          () => { box.dispatchEvent(new InputEvent('beforeinput', { inputType: 'insertText', data: text, bubbles: true, cancelable: true })); },
        ];
        const names = ['paste', 'insertText', 'beforeinput'];
        for (let i = 0; i < ways.length; i++) { selectAll(); ways[i](); await sleep(120); if (has()) { putBy = names[i]; break; } }
        if (!has()) return post(false, "the text couldn't be put in the page's message box (" + names.join(', ') + ' tried)');
      }
      // Sent: the box no longer holds the text, or the message showed up in the conversation.
      const head = clean(text).slice(0, 40);
      const listed = () => wrappers().slice(-6).some(w => w.getAttribute('is-outgoing') !== 'false' && clean(w.innerText).includes(head) &&
        !seenBefore.has(w));
      const seenBefore = new Set(wrappers());
      // (An empty editor can still show words such as its placeholder, so "empty" means the
      // text is gone from it.)
      const sent = () => !norm(current()).includes(want.slice(0, 30)) || listed();
      const waitSent = async ms => { for (let t = 0; t < ms; t += 150) { await sleep(150); if (sent()) return true; } return false; };
      // A click that opened a dialog (a wrong button) is undone at once.
      const overlays = () => document.querySelectorAll('[role="dialog"], mat-dialog-container, .cdk-overlay-pane').length;
      const overlaysBefore = overlays();
      const undoOverlay = () => {
        if (overlays() <= overlaysBefore) return false;
        document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', keyCode: 27, bubbles: true }));
        document.querySelectorAll('.cdk-overlay-backdrop').forEach(b => b.click());
        return true;
      };
      // Only the message box's own Send: inside the compose area first, then buttons named
      // just "Send ..." that are on screen (never "Send feedback" and the like in hidden menus).
      const compose = box.closest('mws-message-compose') || box.closest('form') ||
        (box.parentElement && box.parentElement.parentElement && box.parentElement.parentElement.parentElement) || document.body;
      const shown = b => { const r = b.getBoundingClientRect(); return r.width > 0 && r.height > 0 && !b.closest('[hidden], [aria-hidden="true"]'); };
      const usable = b => !b.disabled && b.getAttribute('aria-disabled') !== 'true' && shown(b) &&
        !/feedback|attach|emoji|gif|sticker|voice|record|photo|image|media|more|option|schedule|cancel|close/i.test(btnLabel(b));
      const sendButtons = () => [...new Set([
        ...compose.querySelectorAll('mws-message-send-button button, button[data-e2e-send-text-button]'),
        ...document.querySelectorAll('mws-message-send-button button, button[data-e2e-send-text-button]'),
        ...[...compose.querySelectorAll('button, [role="button"]')].filter(b => /\bsend\b/i.test(btnLabel(b))),
        ...[...document.querySelectorAll('button')].filter(b => /^\s*send\b(?!.*feedback)/i.test(btnLabel(b))),
      ])].filter(usable);
      const tried = [];
      let btns = [];
      for (let i = 0; i < 20 && !btns.length; i++) { await sleep(60); btns = sendButtons(); }
      const press = async (b, ms) => {
        tried.push('"' + btnLabel(b).slice(0, 30) + '"');
        b.click();
        if (undoOverlay()) { tried.push('(it opened a dialog)'); return false; }
        return waitSent(ms);
      };
      // Where Google ignores scripted input and the app can click for real (macOS): one
      // click and no retries, so a message is never sent twice.
      const needsReal = b => b && window.__grapevineLinuxClick && b.closest('mw-message-send-button');
      // One real click. On Linux, if it provably never reached the button (and the text is
      // still in the box), the scripted ways below are tried as before.
      const linux = !window.__grapevineNativeClick;
      let noClick = false;
      if (window.__grapevineNativeClick || needsReal(btns[0])) {
        const button = btns[0];
        if (!button) return post(false, 'no Send button was found');
        const r = button.getBoundingClientRect(), x = r.left + r.width / 2, y = r.top + r.height / 2;
        const at = document.elementFromPoint(x, y);
        const covered = !at || !button.contains(at);
        if (covered && !linux) return post(false, 'the Send button is covered on the page');
        let arrived = 'no click arrived';
        if (!covered) {
          const heard = e => { arrived = e.isTrusted ? 'a real click arrived' : 'a scripted click arrived'; };
          button.addEventListener('click', heard, { once: true, capture: true });
          window.ipc.postMessage('click|' + x + ',' + y);
          const ok = await waitSent(linux ? 3000 : 8000);
          button.removeEventListener('click', heard, true);
          if (ok || (linux && arrived !== 'no click arrived' && await waitSent(5000))) return post(true, '');
        }
        noClick = linux && arrived === 'no click arrived' && !sent();
        if (!noClick) return post(false, 'unconfirmed, ' + arrived + '; check the Google draft before retrying');
      }
      // 1. The box's Send button.
      if (btns[0] && await press(btns[0], 3000)) return post(true, '');
      // 2. Enter in the box, as when typing on the page.
      if (!sent()) {
        tried.push('Enter');
        box.focus();
        for (const t of ['keydown', 'keypress', 'keyup'])
          box.dispatchEvent(new KeyboardEvent(t, { key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true, cancelable: true }));
        if (await waitSent(3000)) return post(true, '');
      }
      // 3. Other Send buttons, then a last wait (a link's preview can hold a message a moment).
      for (const b of sendButtons().filter(b => b !== btns[0]).slice(0, 2)) {
        if (sent()) return post(true, '');
        if (await press(b, 2500)) return post(true, '');
      }
      if (await waitSent(3000)) return post(true, '');
      undoOverlay();
      const kind = clean(box.getAttribute('placeholder') || box.getAttribute('aria-label') || '').slice(0, 30);
      post(false, "the page didn't send it; tried " + (tried.join(', ') || 'nothing (no Send button)') +
        '; box ' + (isArea ? 'textarea' : 'editable') + (kind ? ' "' + kind + '"' : '') + ', text put by ' + putBy);
    } catch (e) { post(false, String((e && e.message) || e)); }
  };
  // The page shows a message's buttons while the pointer is on it: point at the message
  // and everything it sits in, from the inside out.
  const pointAt = (w, target) => {
    const r = target.getBoundingClientRect();
    const at = { bubbles: true, view: window, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 };
    for (let e = target; e && e !== w.parentElement; e = e.parentElement)
      for (const t of ['pointerover', 'pointerenter', 'mouseover', 'mouseenter', 'pointermove', 'mousemove'])
        e.dispatchEvent(new MouseEvent(t, { ...at, bubbles: !t.endsWith('enter') }));
  };
  // Adds (or, if already chosen, takes back) a reaction through the page's own control.
  // Only the message with exactly this key will do. Reports 'react|ok|' or 'react|fail|<why>'.
  window.__smsDeskReact = async (id, key, emoji) => {
    const post = why => { if (window.ipc) window.ipc.postMessage('react|' + (why ? 'fail|' + clean(why) : 'ok|')); };
    const picker = () => document.querySelector('[data-e2e-message-reactions-selector]');
    const close = () => {
      if (!picker()) return;
      picker().dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', keyCode: 27, bubbles: true }));
      const bd = document.querySelector('.cdk-overlay-backdrop'); if (bd) bd.click();
      else if (picker()) document.body.click();
    };
    const find = () => {
      const found = convId() === id && key ? wrappers().filter(x => msgKey(x) === key) : [];
      return found.length === 1 ? found[0] : null;
    };
    const until = async (get, tries) => {
      for (let i = 0; i < tries; i++) { const v = get(); if (v) return v; await sleep(100); }
      return null;
    };
    const plain = s => (s || '').replace(/\uFE0F/g, '');
    try {
      const w = find();
      if (!w) return post('the message is no longer on the page');
      close();
      w.scrollIntoView({ block: 'center' });
      await sleep(120);
      const target = w.querySelector('mws-message-part-content, .text-msg-content, mws-text-message-part') || w;
      const MENU = '[data-e2e-message-reactions-menu]';
      const opener = await until(() => {
        pointAt(w, target);
        const box = w.getBoundingClientRect();
        return w.querySelector(MENU) || [...document.querySelectorAll(MENU)].find(b => {
          const r = b.getBoundingClientRect(), y = r.top + r.height / 2;
          return r.height > 0 && y > box.top && y < box.bottom;
        });
      }, 12);
      if (!opener) {
        const seen = [...new Set([...w.querySelectorAll('button, [role="button"]')]
          .map(b => clean(b.getAttribute('aria-label') || itemText(b) || '').slice(0, 30)).filter(Boolean))].slice(0, 6).join(', ');
        return post('no reaction button was found on that message (buttons seen: ' + (seen || 'none') + ')');
      }
      opener.click();
      if (!await until(picker, 20)) return post("Google's reaction list didn't open");
      const choices = [...picker().querySelectorAll('[data-e2e-message-reaction]')];
      const choice = choices.find(b => plain(b.getAttribute('data-e2e-message-reaction')) === plain(emoji));
      if (!choice) {
        const offered = choices.map(b => b.getAttribute('data-e2e-message-reaction')).join(' ');
        close();
        return post('Google does not offer ' + emoji + ' here (offered: ' + (offered || 'none') + ')');
      }
      if (find() !== w) { close(); return post('the chat changed before the reaction was sent'); }
      const before = reactionsOf(w);
      const changed = () => { const now = find(); return now && reactionsOf(now) !== before; };
      const pressed = choice.getAttribute('aria-pressed');
      choice.click();
      // Google took the click if the list closed, the choice flipped or the badges changed.
      const taken = () => !picker() || !choice.isConnected || choice.getAttribute('aria-pressed') !== pressed || changed();
      // Otherwise one real click. Only then: a second click on a taken choice would undo it.
      if (!await until(taken, 60) && window.ipc) {
        const r = choice.getBoundingClientRect();
        window.ipc.postMessage('newclick|' + Math.round(r.left + r.width / 2) + ',' + Math.round(r.top + r.height / 2));
      }
      const done = await until(changed, 50);
      close();
      post(done ? '' : "Google didn't show the reaction");
    } catch (e) { close(); post(String((e && e.message) || e)); }
  };
  // Replies to one message: finds it (by its key, else the nth message from the end, checked
  // against the start of its text), opens the page's own Reply for it, then sends as usual.
  // The page offers Reply only in RCS chats; elsewhere this reports 'send|fail|noreply'.
  window.__smsDeskReply = async (id, key, fromEnd, snippet, text) => {
    const post = (ok, why) => { if (window.ipc) window.ipc.postMessage('send|' + (ok ? 'ok' : 'fail') + '|' + clean(why || '')); };
    const r = await window.__smsDeskReplyOpen(id, key, fromEnd, snippet);
    if (r !== 'ok') return post(false, r.startsWith('fail:') ? r.slice(5) : r);
    return window.__smsDeskSend(id, text);
  };
  // Opens the page's own Reply for one message: 'ok', 'noreply', 'replymissing:<labels>' or
  // 'fail:<why>'.
  window.__smsDeskEdit = async (id, key) => {
    const result = await window.__smsDeskReplyOpen(id, key, 0, '', true);
    if (result !== 'ok' && window.ipc)
      window.ipc.postMessage('action|ok|edit|Edit is unavailable for this message');
  };
  window.__smsDeskReplyOpen = async (id, key, fromEnd, snippet, editing = false) => {
    const post = (ok, why) => ok ? 'ok' : (why === 'noreply' || why.startsWith('replymissing:') ? why : 'fail:' + clean(why));
    try {
      if (convId() !== id) return post(false, 'the chat is not open on the page');
      const all = wrappers();
      const head = clean(snippet).slice(0, 40);
      const hasText = w => !head || clean(w.innerText).includes(head);
      let w = key ? all.find(x => msgKey(x) === key) : null;
      // Editing must never fall back to another message or a normal send.
      if (editing && (!w || all.filter(x => msgKey(x) === key).length !== 1)) return 'missing';
      if (!w) { const n = all[all.length - 1 - fromEnd]; if (n && hasText(n)) w = n; }
      if (!w && head) w = [...all].reverse().find(hasText);
      if (!w) return post(false, 'the message was not found on the page');
      w.scrollIntoView({ block: 'center' });
      await sleep(120);
      const target = w.querySelector('mws-message-part-content, .text-msg-content, mws-text-message-part') || w;
      // The page shows a message's buttons while the pointer is on it: point at the message
      // and everything it sits in, from the inside out.
      const hover = () => pointAt(w, target);
      hover();
      await sleep(250);
      const REPLY = editing ? /^edit( message)?$/i : /\breply\b/i;
      const label = b => clean(b.getAttribute('aria-label') || b.getAttribute('title') || b.getAttribute('data-tooltip') || itemText(b) || '');
      const box = w.getBoundingClientRect();
      // Buttons inside the message, or drawn beside it (on its row) by the page.
      const near = () => {
        const inside = [...w.querySelectorAll('button, [role="button"]')];
        if (editing) return inside;
        const row = [...document.querySelectorAll('button, [role="button"]')].filter(b => {
          if (inside.includes(b) || b.closest('mws-message-compose, mws-conversations-list, nav')) return false;
          const r = b.getBoundingClientRect();
          return r.width > 0 && r.bottom > box.top - 4 && r.top < box.bottom + 4;
        });
        return inside.concat(row);
      };
      const menuReply = async () => {
        for (let i = 0; i < 15; i++) {
          await sleep(70);
          const m = menuItems().concat([...document.querySelectorAll('[role="menu"] button, .cdk-overlay-pane button')])
            .find(x => REPLY.test(itemText(x) || label(x)));
          if (m) return m;
        }
        document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', keyCode: 27, bubbles: true }));
        const bd = document.querySelector('.cdk-overlay-backdrop'); if (bd) bd.click();
        return null;
      };
      let btn = near().find(b => REPLY.test(label(b)));
      if (!btn) {
        // Some layouts keep Reply in the message's "more options" menu.
        const more = near().find(b => /more|option|action/i.test(label(b)));
        if (more) { more.click(); btn = await menuReply(); hover(); }
      }
      if (!btn) {
        // Or in the menu a right-click on the message opens.
        const r = target.getBoundingClientRect();
        target.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, view: window, button: 2,
          clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 }));
        btn = await menuReply();
      }
      if (!btn) {
        // The message box says which kind of chat this is ("RCS message" or "Text message").
        const input = document.querySelector('mws-message-compose textarea, mws-message-compose [contenteditable="true"], textarea');
        const kind = input ? (input.getAttribute('placeholder') || input.getAttribute('aria-label') || '') : '';
        if (/text message|\bsms\b|\bmms\b/i.test(kind) && !/rcs/i.test(kind)) return post(false, 'noreply');
        // Not an SMS chat, so the Reply control just wasn't found: say which buttons were there
        // (their labels only) so it can be fixed.
        const seen = [...new Set(near().map(b => label(b).slice(0, 30)).filter(Boolean))].slice(0, 8).join(', ');
        return post(false, 'replymissing:' + (seen || 'none'));
      }
      if (editing && (convId() !== id || !w.isConnected || msgKey(w) !== key)) return 'missing';
      btn.click();
      await sleep(250);
      return 'ok';
    } catch (e) { return post(false, String((e && e.message) || e)); }
  };
  const check = () => {
    try {
      const listShown = !!document.querySelector(
        'mws-conversations-list, mws-conversation-list-item, mws-conversation-container, a[href*="/conversations/"]');
      const p = location.pathname;
      const onList = /\/conversations/.test(p) ||
        (location.hostname === 'messages.google.com' && p.startsWith('/web') &&
         !/welcome|authentication|signin|sign-in|setup|pair|qr/i.test(p) &&
         !document.querySelector('mws-qr-code, mw-qr-code, [data-e2e-qr-code]'));
      // Sign-in and pairing screens have no list to hide.
      if (!listShown && !onList) settle();
      const msg = 'status|' + (listShown ? '2' : onList ? '1' : '0') + '|' + location.href;
      if (msg !== last && window.ipc) { last = msg; window.ipc.postMessage(msg); }
      const chats = readChats();
      if (chats !== lastChats && window.ipc) { lastChats = chats; window.ipc.postMessage('chats|' + chats); }
      const away = useHere() ? '1' : '0';
      if (away !== lastAway && window.ipc) { lastAway = away; window.ipc.postMessage('elsewhere|' + away); }
      if (hideList) applyHide();
    } catch (e) {}
  };
  // Google keeps Messages active on one computer at a time; the others show "Use here".
  const useHere = () => [...document.querySelectorAll('button, [role="button"]')]
    .find(b => /^use here$/i.test(clean(b.textContent)) && !b.closest('mws-message-wrapper, mws-messages-list'));
  window.__smsDeskUseHere = () => { const b = useHere(); if (b) b.click(); };
  let pending = false;
  const soon = () => { if (!pending) { pending = true; setTimeout(() => { pending = false; check(); }, 400); } };
  const start = () => {
    check();
    reportConv();
    // Hide the list in the same moment it is added, before the page is next drawn. The open
    // conversation is read again only when something in it changed, and the chat list only
    // when something outside the conversation did (reading them is the page's costliest work).
    new MutationObserver(recs => {
      if (hideList) { try { applyHide(); } catch (e) {} }
      const l = msgList();
      if (!l) { soon(); soonConv(); return; }
      let inside = false, outside = false;
      for (const r of recs) {
        if (l.contains(r.target)) inside = true;
        else { outside = true; if (r.target.contains(l)) inside = true; }
        if (inside && outside) break;
      }
      if (outside) soon();
      if (inside) soonConv();
    }).observe(document.documentElement, { childList: true, characterData: true, subtree: true });
    // A slow sweep in case a change was missed.
    setInterval(() => { check(); reportConv(); }, 2000);
  };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start); else start();
})();"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SettingsTab {
    MessagingApps,
    Display,
    Updates,
    About,
}

/// Command-line options.
pub struct Args {
    /// `--screenshot <file.png>`: open quietly, save a picture of the window and quit.
    pub screenshot: Option<PathBuf>,
    /// `--url <address>`: start page (only messages.google.com pages are accepted).
    pub start_url: String,
    /// `--sample-chats`: fill the chat list with made-up rows (for checking the layout).
    pub sample_chats: bool,
    pub show_setup: bool,
    /// `--signal-link-check` (with `--screenshot` only): ask Signal for a linking code in the
    /// throwaway check folder and capture the code screen, proving the connection works.
    pub signal_link_check: bool,
    /// `--theme <name>`: colour theme for this run only (for checking how themes look).
    pub theme: Option<String>,
    /// `--ui-scale <percent>`: interface size for this run only.
    pub ui_scale: Option<u16>,
    /// `--sample-google` (with `--sample-chats`): open a made-up Google Messages chat in the
    /// app's own chat screen.
    pub sample_google: bool,
    /// `--sample-elsewhere` (with `--sample-chats`): Messages is active on another computer.
    pub sample_elsewhere: bool,
    /// `--show-archived` (with `--sample-chats`): the archived section, turned on and open.
    pub show_archived: bool,
    /// `--show-photo` (with `--sample-chats`): open the sample picture large.
    pub show_photo: bool,
    /// `--show-new-chat` / `--show-contacts` (with `--sample-chats`): the New chat picker.
    pub show_new_chat: bool,
    pub show_contacts: bool,
    /// Open a Settings tab at startup for screenshot checks.
    pub settings_tab: Option<SettingsTab>,
}

fn arg_after(args: &[String], flag: &str) -> Option<String> {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned()
}

/// Where the web engine keeps cookies and pairing, so the phone stays paired between launches.
/// Screenshot checks use a throwaway folder so they never touch the person's session.
pub fn data_dir(screenshot: bool) -> PathBuf {
    if screenshot {
        return std::env::temp_dir().join("grapevine-check");
    }
    #[cfg(windows)]
    {
        app_folder().join("WebView2")
    }
    #[cfg(not(windows))]
    {
        app_folder()
    }
}

/// The app's own folder (pairing, Signal, theme). The app used to be called "SMS Desk"; its
/// folder is moved to the new name once, so nothing has to be paired or linked again. If the
/// old folder can't be moved (an old copy still running), it's used where it is.
pub fn app_folder() -> PathBuf {
    static FOLDER: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    FOLDER
        .get_or_init(|| {
            #[cfg(windows)]
            let (base, new, old) = (
                std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir),
                APP_NAME,
                OLD_APP_NAME,
            );
            #[cfg(target_os = "macos")]
            let (base, new, old) = (
                std::env::var_os("HOME")
                    .map(|h| PathBuf::from(h).join("Library/Application Support"))
                    .unwrap_or_else(std::env::temp_dir),
                "Grapevine",
                "SMS Desk",
            );
            #[cfg(not(any(windows, target_os = "macos")))]
            let (base, new, old) = (
                std::env::var_os("XDG_DATA_HOME")
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                    .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
                    .unwrap_or_else(std::env::temp_dir),
                "grapevine",
                "sms-desk",
            );
            move_old_folder(&base.join(old), &base.join(new))
        })
        .clone()
}

/// Moves `old` to `new` when only `old` exists; returns the folder to use.
fn move_old_folder(old: &Path, new: &Path) -> PathBuf {
    if !new.exists() && old.is_dir() && std::fs::rename(old, new).is_err() {
        return old.to_path_buf();
    }
    new.to_path_buf()
}

/// Google Messages puts the unread count in the page title as "(3) …".
pub fn parse_unread(title: &str) -> u32 {
    let t = title.trim_start();
    if let Some(rest) = t.strip_prefix('(') {
        if let Some(end) = rest.find(')') {
            return rest[..end].trim().trim_end_matches('+').parse().unwrap_or(0);
        }
    }
    0
}

/// Whether an address is the signed-in part of Google Messages (used on Linux, where the
/// engine reports in-page address changes): the conversation list, or any Messages page
/// that isn't the welcome, sign-in or pairing screen.
#[cfg_attr(windows, allow(dead_code))]
pub fn page_looks_connected(url: &str) -> bool {
    let rest = url.strip_prefix("https://").unwrap_or("");
    let (host, path) = rest.split_once('/').map(|(h, p)| (h, format!("/{p}"))).unwrap_or((rest, String::new()));
    if path.contains("/conversations") {
        return true;
    }
    let lower = path.to_ascii_lowercase();
    host == "messages.google.com"
        && lower.starts_with("/web")
        && !["welcome", "authentication", "signin", "sign-in", "setup", "pair", "qr"].iter().any(|w| lower.contains(w))
}

/// Shared window, taskbar and Linux launcher artwork.
pub fn icon_rgba() -> (Vec<u8>, u32) {
    let icon = image::load_from_memory(include_bytes!("icons/grapevine-v2.png"))
        .expect("bundled Grapevine icon").into_rgba8();
    let size = icon.width();
    (icon.into_raw(), size)
}

/// `--write-icon <file.png>`: saves the icon (used when building the Linux package).
fn write_icon_png(path: &Path) -> Result<(), String> {
    let (rgba, n) = icon_rgba();
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), n, n);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    w.write_image_data(&rgba).map_err(|e| e.to_string())?;
    w.finish().map_err(|e| e.to_string())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(path) = arg_after(&args, "--write-icon") {
        if let Err(e) = write_icon_png(Path::new(&path)) {
            eprintln!("could not write the icon: {e}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(url) = arg_after(&args, "--fetch-preview") {
        linkpreview::print_preview(&url);
        return;
    }
    let parsed = Args {
        screenshot: arg_after(&args, "--screenshot").map(PathBuf::from),
        start_url: arg_after(&args, "--url")
            .filter(|u| u.starts_with("https://messages.google.com/"))
            .unwrap_or_else(|| HOME_URL.to_owned()),
        show_setup: args.iter().any(|a| a == "--show-setup"),
        sample_chats: args.iter().any(|a| a == "--sample-chats"),
        signal_link_check: args.iter().any(|a| a == "--signal-link-check"),
        theme: arg_after(&args, "--theme"),
        ui_scale: arg_after(&args, "--ui-scale").and_then(|s| s.parse().ok()),
        sample_google: args.iter().any(|a| a == "--sample-google"),
        sample_elsewhere: args.iter().any(|a| a == "--sample-elsewhere"),
        show_archived: args.iter().any(|a| a == "--show-archived"),
        show_photo: args.iter().any(|a| a == "--show-photo"),
        show_new_chat: args.iter().any(|a| a == "--show-new-chat"),
        show_contacts: args.iter().any(|a| a == "--show-contacts"),
        settings_tab: if args.iter().any(|a| a == "--show-updates") {
            Some(SettingsTab::Updates)
        } else if args.iter().any(|a| a == "--show-about") {
            Some(SettingsTab::About)
        } else if args.iter().any(|a| a == "--show-display") {
            Some(SettingsTab::Display)
        } else if args.iter().any(|a| a == "--show-options") {
            Some(SettingsTab::MessagingApps)
        } else {
            None
        },
    };

    #[cfg(any(windows, target_os = "macos"))]
    let code = desktop::run(parsed);
    #[cfg(target_os = "linux")]
    let code = linux::run(parsed);
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    let code = {
        let _ = parsed;
        eprintln!("{APP_NAME} runs on Windows and Linux.");
        1
    };
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::{page_looks_connected, parse_unread};

    #[test]
    fn unread_from_title() {
        assert_eq!(parse_unread("(3) Messages for web"), 3);
        assert_eq!(parse_unread("Messages for web"), 0);
        assert_eq!(parse_unread("(99+) Messages"), 99);
    }

    #[test]
    fn connected_pages() {
        assert!(page_looks_connected("https://messages.google.com/web/conversations"));
        assert!(page_looks_connected("https://messages.google.com/web/conversations/123"));
        assert!(page_looks_connected("https://messages.google.com/web/u/0/"));
        assert!(!page_looks_connected("https://messages.google.com/web/welcome"));
        assert!(!page_looks_connected("https://messages.google.com/web/authentication"));
        assert!(!page_looks_connected("https://accounts.google.com/signin"));
        assert!(!page_looks_connected(""));
    }

    #[test]
    fn old_folder_moves_to_new_name() {
        let root = std::env::temp_dir().join(format!("grapevine-move-test-{}", std::process::id()));
        let (old, new) = (root.join("SMS Desk"), root.join("Grapevine"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("theme.txt"), "Ocean").unwrap();
        assert_eq!(super::move_old_folder(&old, &new), new);
        assert_eq!(std::fs::read_to_string(new.join("theme.txt")).unwrap(), "Ocean");
        assert!(!old.exists());
        // Once moved (or on a fresh computer), the new folder is simply used.
        assert_eq!(super::move_old_folder(&old, &new), new);
        // Tidy up by moving the test folder aside under the temp folder.
        let _ = std::fs::rename(&root, std::env::temp_dir().join(format!("grapevine-move-done-{}", std::process::id())));
    }
}
