Name:           sms-desk
Version:        %{app_version}
Release:        1%{?dist}
Summary:        Small native desktop window for Google Messages for Web
License:        MIT
URL:            https://messages.google.com/web/
ExclusiveArch:  x86_64

Source0:        sms-desk
Source1:        sms-desk.png
Source2:        sms-desk.desktop
Source3:        sms-desk.metainfo.xml

# The program is built beforehand (see build-rpm.sh); the library requirements
# (GTK 3, WebKitGTK 4.1, ...) are added automatically from the program itself.
%global debug_package %{nil}
%global __strip /bin/true

%description
SMS Desk shows Google Messages for Web in its own small window, using the
WebKitGTK engine your system already provides instead of bundling a browser.
Sign in once and your phone stays paired; links open in your normal browser.

%prep

%build

%install
install -Dm0755 %{SOURCE0} %{buildroot}%{_bindir}/sms-desk
install -Dm0644 %{SOURCE1} %{buildroot}%{_datadir}/icons/hicolor/64x64/apps/sms-desk.png
install -Dm0644 %{SOURCE2} %{buildroot}%{_datadir}/applications/sms-desk.desktop
install -Dm0644 %{SOURCE3} %{buildroot}%{_metainfodir}/sms-desk.metainfo.xml

%files
%{_bindir}/sms-desk
%{_datadir}/icons/hicolor/64x64/apps/sms-desk.png
%{_datadir}/applications/sms-desk.desktop
%{_metainfodir}/sms-desk.metainfo.xml

%changelog
* Wed Dec 23 2026 SMS Desk builder - 0.3.0-1
- Avoid a blank page with NVIDIA graphics on Wayland; install notes for Bazzite and
  other Fedora Atomic systems.
* Mon Dec 21 2026 SMS Desk builder - 0.2.0-1
- First Linux package.
