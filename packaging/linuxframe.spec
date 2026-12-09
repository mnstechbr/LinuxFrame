%global debug_package %{nil}

Name:           linuxframe
Version:        0.1.13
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

%files
%license LICENSE
%license ui/assets/pixelify-OFL.txt
%doc ui/README.md
%{_bindir}/linuxframe
%{_datadir}/applications/local.LinuxFrame.desktop
%{_datadir}/icons/hicolor/256x256/apps/linuxframe.png

%changelog
* Wed Dec 09 2026 mnstechbr - 0.1.13-1
- New Hoje (Today) page: Foundry with a notice when ready, daily syndicate standing,
  Nightwave done and left, relic plan (platinum, ducats, refine to Radiant), ducats for
  Baro with a notice when he arrives, and market prices of the account's rivens.
- Reward strip: larger, higher contrast text, parts never cut, and a "Melhor escolha"
  badge with the reason (missing part, more platinum or more ducats).
- Rewards: a name that contains a shorter one (Sarofang/Fang) is read correctly.
- Combos follow the player's own avatar; Equinox, Ivara and Wisp get a key card.
- Idle: the app wakes less often while hidden in the tray.

* Fri Dec 04 2026 mnstechbr - 0.1.12-1
- Settings: "Atualizar agora" downloads the new version, installs it and reopens the app.
- Windows: first version, built by GitHub with Tesseract included.

* Fri Dec 04 2026 mnstechbr - 0.1.11-1
- Market: item cards with images, a trade-window preview and recent trades.
- Market: trades confirmed in the game close the matching warframe.market order.
- Dependencies: cookie updated to 0.18.3 (RUSTSEC-2026-0594).

* Wed Dec 02 2026 mnstechbr - 0.1.10-1
- Combos: the card only shows in a mission with a combo Warframe (not in the launcher or login).
- Rewards: the matchmaking banner no longer opens the strip; card spacing is clamped.
- Tray: the strip and combos windows leave the taskbar right away.

* Mon Nov 30 2026 mnstechbr - 0.1.9-1
- Combos: the card shows as the mission loads; EE.log now names the passive with ".lua" and the
  card waited for the inventory at the end of the mission.

* Mon Nov 30 2026 mnstechbr - 0.1.8-1
- The reward strip no longer shows in the taskbar when the window manager kept it managed
  after startup; it is checked against the client list and floated again.

* Mon Nov 30 2026 mnstechbr - 0.1.7-1
- No background service: the linuxframe-coletor user unit and the --record mode are gone.
  LinuxFrame follows the game only while it is open (window or tray).

* Mon Nov 30 2026 mnstechbr - 0.1.6-1
- On-screen combos: a small card with Dante's and Lavos' combos (keys and effect) over the
  focused game, following keys 1-4 as they are pressed; size and position in Settings.
- The inventory export names the Warframe of the active loadout.
- The reward strip no longer stays in the taskbar while the app is in the tray.

* Sun Nov 29 2026 mnstechbr - 0.1.5-1
- Farm: a relic's name opens where to farm the relic; owned vaulted relics say how to get more.
- Local diagnostics, only where ~/.local/share/linuxframe/diagnostico exists: reward-screen
  timings, readings, strip placement and captures; slow frames, errors, panics and memory.

* Sun Nov 29 2026 mnstechbr - 0.1.4-1
- Closing the window keeps LinuxFrame in the system tray; the tray reopens it or quits.
  Opening the app again brings back the running one.
- About 40% less memory at idle (two malloc arenas, freed heap returned after parsing,
  Tesseract loaded only during fissures); the recorder scans for the game less often.
- History: rows from older databases and missing balances no longer make changes.
- Drop tables: a truncated cache is downloaded again and replaced atomically.
- Reward reader: the word that tells parts apart must be on the card; wider card spacings;
  a replaced EE.log is read from its start.
- Market: variant picker for items with several (fish), lot-sized edits.
- Strip shows "—" for parts of unknown ownership; thumbnail cleanup uses a list of downloads.

* Sun Nov 29 2026 mnstechbr - 0.1.3-1
- History: a snapshot that skips an inventory group no longer records losses and gains;
  the reward strip says ownership is unknown for parts the snapshot did not cover.
- Farm: relic routes say where to farm more of the relic (missions, bounties, Kuva);
  the suggested plan skips vaulted routes; the owned refinement with the best chance is used;
  the real pace counts missions without a drop.
- Reward strip: card slots come from the game's grid, so split or missing names keep their place.
- Market: exact variant or an error, Ayatan sculptures refused, "Sold" closes whole lots.
- Thumbnail cleanup only touches files the app downloaded.

* Sun Nov 29 2026 mnstechbr - 0.1.2-1
- Reward assistant marks ambiguous cards as not recognized instead of guessing, keeps their place,
  waits for EE.log if the game has not run yet and shows in Settings whether it is watching.
- Market lists relics per refinement owned and keeps the publish result if the order list fails to reload.
- Failed price fetches keep the last good price; catalog 304 handled; thumbnail cleanup only deletes images.
- Desktop entry path quoted; Pixelify font license shipped; first-run and Market messages in English.

* Sun Nov 29 2026 mnstechbr - 0.1.1-1
- Item catalog updated daily from WFCD and kept in the local database.
- Reward assistant logs the time from screen detected to strip ready.

* Sun Nov 29 2026 mnstechbr - 0.1.0-1
- First package: inventory, farm, statistics, market and the relic reward assistant.
