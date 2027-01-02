Name:           grapevine
Version:        %{app_version}
Release:        %{build_number}%{?dist}
Summary:        Combined desktop inbox for Google Messages and Signal
License:        AGPL-3.0-only
Requires:       /usr/bin/secret-tool, fontconfig, dejavu-sans-fonts, libxkbcommon-x11, libXcursor, libXi, libXrandr, libGL.so.1()(64bit), libEGL.so.1()(64bit)
Requires:       /usr/bin/xdg-open
Recommends:     google-noto-emoji-color-fonts
Recommends:     xorg-x11-server-Xwayland
URL:            https://messages.google.com/web/
ExclusiveArch:  x86_64

# The app used to be packaged as "sms-desk"; installing this replaces it.
Obsoletes:      sms-desk < 0.4.0
Provides:       sms-desk = %{version}-%{release}

Source0:        grapevine
Source1:        grapevine.png
Source2:        grapevine.desktop
Source3:        grapevine.metainfo.xml

# The program is built beforehand (see build-rpm.sh); the library requirements
# (GTK 3, WebKitGTK 4.1, ...) are added automatically from the program itself.
%global debug_package %{nil}
%global __strip /bin/true

%description
Grapevine combines Google Messages and Signal in one searchable inbox.
It uses WebKitGTK for Google pairing and the desktop keyring for Signal.

%prep

%build

%install
install -Dm0755 %{SOURCE0} %{buildroot}%{_bindir}/grapevine
install -Dm0644 %{SOURCE1} %{buildroot}%{_datadir}/icons/hicolor/256x256/apps/grapevine.png
install -Dm0644 %{SOURCE2} %{buildroot}%{_datadir}/applications/grapevine.desktop
install -Dm0644 %{SOURCE3} %{buildroot}%{_metainfodir}/grapevine.metainfo.xml

%files
%{_bindir}/grapevine
%{_datadir}/icons/hicolor/256x256/apps/grapevine.png
%{_datadir}/applications/grapevine.desktop
%{_metainfodir}/grapevine.metainfo.xml

%changelog
* Fri Jan 01 2027 Grapevine builder - 0.5.2~rc3-42
- Create and name group chats from the address book
- The sender's name is shown above each message in group chats
- Linux: click Google's Send button for real, which group chats need

* Thu Dec 31 2026 Grapevine builder - 0.5.2~rc2-41
- Ask Google's Block and report question in the app instead of showing its page

* Wed Dec 30 2026 Grapevine builder - 0.5.2~rc1-40
- Received Google Messages can be reacted to, and their reactions are shown.

* Wed Dec 30 2026 Grapevine builder - 0.5.1-39
- 0.5.1 release: in-app updates, message status marks, Display settings, unread sync and archived chats.

* Wed Dec 30 2026 Grapevine builder - 0.5.1~rc14-38
- Clicking an archived Google chat asks to unarchive it, then opens it.

* Wed Dec 30 2026 Grapevine builder - 0.5.1~rc13-37
- Opens an archived Google chat with a real click when a scripted one does nothing.

* Wed Dec 30 2026 Grapevine builder - 0.5.1~rc12-36
- Waits for Google's archived chats to arrive from the phone.

* Wed Dec 30 2026 Grapevine builder - 0.5.1~rc11-35
- Reads Google's archived chats from the box it shows them in; open and unarchive from the list.

* Wed Dec 30 2026 Grapevine builder - 0.5.1~rc10-34
- Says why Google's archived chats could not be read.

* Wed Dec 30 2026 Grapevine builder - 0.5.1~rc9-33
- Archived chats are off the chat list unless turned on in Settings > Display, and Google's are listed in the app.

* Wed Dec 30 2026 Grapevine builder - 0.5.1~rc8-32
- A chat no longer jumps to earlier messages while its pictures and previews load.

* Tue Dec 29 2026 Grapevine builder - 0.5.1~rc7-31
- Open in Google's page moved to the chat menu; less flicker between chats on Windows.

* Tue Dec 29 2026 Grapevine builder - 0.5.1~rc6-30
- Blink while messages are unread; say when Google Messages is active elsewhere.

* Tue Dec 29 2026 Grapevine builder - 0.5.1~rc5-29
- Signal read state follows your other devices; Display settings with UI scaling and Star Term's themes.

* Tue Dec 29 2026 Grapevine builder - 0.5.1~rc4-28
- Claude links are previewed without clicking; shared files can be opened; the scroll bar no longer covers the chat.

* Tue Dec 29 2026 Grapevine builder - 0.5.1~rc3-27
- Show sent, delivered and read marks on your messages.

* Tue Dec 29 2026 Grapevine builder - 0.5.1~rc2-26
- Keep update progress visible after closing Settings.

* Tue Dec 29 2026 Grapevine builder - 0.5.1~rc1-25
- Check for updates at startup and from Settings, install them and restart.

* Mon Dec 28 2026 Grapevine builder - 0.5.0-24
- First public release.

* Mon Dec 28 2026 Grapevine builder - 0.4.0-23
- New Signal chat lists only people in the phone's address book.

* Mon Dec 28 2026 Grapevine builder - 0.4.0-22
- Service badges in the New chat dialog.

* Mon Dec 28 2026 Grapevine builder - 0.4.0-21
- New chat asks for the service and lists its contacts.

* Mon Dec 28 2026 Grapevine builder - 0.4.0-20
- macOS: send through Google Messages with a real click; colour emoji.

* Mon Dec 28 2026 Grapevine builder - 0.4.0-19
- macOS support added to the shared source.

* Mon Dec 28 2026 Grapevine builder - 0.4.0-18
- Clickable links in messages; chat actions stay in the app; archived Messages chats; no flash between chats.

* Sat Dec 26 2026 Grapevine builder - 0.4.0-17
- Improve chat focus, paste, emoji, spacing and Google history loading.

* Fri Dec 25 2026 Grapevine builder - 0.4.0-16
- Show the build number in About, and add Set up buttons in Settings.

* Fri Dec 25 2026 Grapevine builder - 0.4.0-15
- Click a chat picture to see it large.

* Fri Dec 25 2026 Grapevine builder - 0.4.0-14
- Use browser mouse input for Google image sends on Windows.

* Fri Dec 25 2026 Grapevine builder - 0.4.0-13
- Recognize Google Messages attachment carousel items and wait for uploads.

* Fri Dec 25 2026 Grapevine builder - 0.4.0-12
- Improve Google Messages attachment handling and native composer focus.

* Fri Dec 25 2026 Grapevine builder - 0.4.0-11
- Paste and send clipboard images in Google Messages and Signal.

* Fri Dec 25 2026 Grapevine builder - 0.4.0-10
- Show inline photos in Google Messages and Signal chats.

* Fri Dec 25 2026 Grapevine builder - 0.4.0-9
- Show Get Started on each launch until a messaging service is connected.

* Fri Dec 25 2026 Grapevine builder - 0.4.0-8
- Avoid WebKit DMA-BUF startup crashes on VMware X11 and XWayland desktops.

* Fri Dec 25 2026 Grapevine builder - 0.4.0-7
- Guide new users through messaging app selection and pairing.

* Fri Dec 25 2026 Grapevine builder - 0.4.0-6
- Install the approved grape and chat balloon icon.

* Fri Dec 25 2026 Grapevine builder - 0.4.0-5
- Edit sent messages, order chats by activity and group timestamps.

* Thu Dec 24 2026 Grapevine builder - 0.4.0-4
- Keep native chats visible, sync title bars and distinguish Settings tabs.

* Wed Dec 23 2026 Grapevine builder - 0.4.0-3
- Share the desktop inbox, Signal support, chat controls and settings with Windows.

* Wed Dec 23 2026 Grapevine builder - 0.4.0-2
- Rebuild the Linux desktop client from the current 0.4.0 source.

* Wed Dec 23 2026 Grapevine builder - 0.4.0-1
- Renamed from SMS Desk to Grapevine; replaces the sms-desk package, and the app moves
  its saved pairing to the new name on first start.
* Wed Dec 23 2026 SMS Desk builder - 0.3.0-1
- Avoid a blank page with NVIDIA graphics on Wayland; install notes for Bazzite and
  other Fedora Atomic systems.
* Mon Dec 21 2026 SMS Desk builder - 0.2.0-1
- First Linux package.
