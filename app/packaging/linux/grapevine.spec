Name:           grapevine
Version:        %{app_version}
Release:        2%{?dist}
Summary:        Small native desktop window for Google Messages for Web
License:        MIT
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
Grapevine shows Google Messages for Web in its own small window, using the
WebKitGTK engine your system already provides instead of bundling a browser.
Sign in once and your phone stays paired; links open in your normal browser.

%prep

%build

%install
install -Dm0755 %{SOURCE0} %{buildroot}%{_bindir}/grapevine
install -Dm0644 %{SOURCE1} %{buildroot}%{_datadir}/icons/hicolor/64x64/apps/grapevine.png
install -Dm0644 %{SOURCE2} %{buildroot}%{_datadir}/applications/grapevine.desktop
install -Dm0644 %{SOURCE3} %{buildroot}%{_metainfodir}/grapevine.metainfo.xml

%files
%{_bindir}/grapevine
%{_datadir}/icons/hicolor/64x64/apps/grapevine.png
%{_datadir}/applications/grapevine.desktop
%{_metainfodir}/grapevine.metainfo.xml

%changelog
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
