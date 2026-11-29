%global debug_package %{nil}

Name:           linuxframe
Version:        0.1.1
Release:        1%{?dist}
Summary:        Warframe companion for Linux: inventory, farm, market and relic rewards
License:        GPL-3.0-or-later
URL:            https://github.com/mnstechbr/LinuxFrame
# git archive --prefix=linuxframe-%%{version}/ -o linuxframe-%%{version}.tar.gz HEAD
Source0:        %{name}-%{version}.tar.gz

BuildRequires:  cargo
BuildRequires:  rust
BuildRequires:  desktop-file-utils
# The reward assistant loads Tesseract at run time; the market login keeps its key with secret-tool.
Requires:       tesseract-libs
Requires:       tesseract-langpack-eng
Requires:       libsecret
Recommends:     tesseract-langpack-por

%description
LinuxFrame follows the Warframe inventory while the game runs under Steam and Proton,
shows the collection, farm routes, statistics and warframe.market orders, and puts the
value of each relic reward on screen during the fissure reward choice.

%prep
%autosetup

%build
cd ui
cargo build --release --locked

%install
install -Dm755 ui/target/release/linuxframe %{buildroot}%{_bindir}/linuxframe
install -Dm644 ui/assets/linuxframe-256.png %{buildroot}%{_datadir}/icons/hicolor/256x256/apps/linuxframe.png
sed 's|^Exec=.*|Exec=linuxframe|' ui/local.LinuxFrame.desktop > local.LinuxFrame.desktop
desktop-file-install --dir=%{buildroot}%{_datadir}/applications local.LinuxFrame.desktop
sed 's|^ExecStart=.*|ExecStart=%{_bindir}/linuxframe --record|' systemd/linuxframe-coletor.service > linuxframe-coletor.service
install -Dm644 linuxframe-coletor.service %{buildroot}%{_userunitdir}/linuxframe-coletor.service

%files
%license LICENSE
%doc ui/README.md
%{_bindir}/linuxframe
%{_datadir}/applications/local.LinuxFrame.desktop
%{_datadir}/icons/hicolor/256x256/apps/linuxframe.png
%{_userunitdir}/linuxframe-coletor.service

%changelog
* Sun Nov 29 2026 mnstechbr - 0.1.1-1
- Item catalog updated daily from WFCD and kept in the local database.
- Reward assistant logs the time from screen detected to strip ready.

* Sun Nov 29 2026 mnstechbr - 0.1.0-1
- First package: inventory, farm, statistics, market and the relic reward assistant.
