<div align="center">

<img src="docs/intro.gif" width="760" alt="Fortnite Friend Cleaner launch animation">

# Fortnite Friend Cleaner

**Clean up a bloated Epic Games / Fortnite friends list in minutes, not evenings.**
Native Windows app · single 6 MB `.exe` · no install · no passwords typed into the app

[**⬇ Download the latest release**](https://github.com/zxcozonofficial-dev/FortniteFriendCleaner/releases/latest)

</div>

> [!WARNING]
> **Unofficial tool. Use at your own risk.**
> This app talks to Epic's friends service through Epic's own **internal** OAuth client
> (the one the Fortnite Switch client uses). That client is not a public API: Epic did not
> make it for third-party apps and can change or disable it at any time, and the app will
> then stop working until it is updated. Fortnite Friend Cleaner is not affiliated with,
> endorsed by or supported by Epic Games, Inc. Removing a friend is permanent on Epic's side.

---

## What it does

Epic caps friend lists, and years of lobby invites, giveaway adds and random requests fill it up.
Fortnite only lets you remove people one by one. This app loads your whole list and lets you
remove hundreds at once while keeping the people you care about.

<img src="docs/queue.png" alt="Main window with friends queued for removal">

- **Sign in through Epic's own website.** The app opens `epicgames.com/activate`; you log in
  there (2FA works as usual). The app never sees your password.
- **Friends, incoming and outgoing requests** in one fast table, even with 1,000+ entries.
- **Filters:** `0 mutual`, `> 1 year` old, protected or unprotected, plus search across
  Epic name, alias, PSN / Xbox / Switch / Steam names and account ID.
- **Protection:** lock anyone you want to keep. Starred favorites are protected
  automatically. Protected accounts are pinned to the top of the list and can never be queued.
- **Quick selection:** click rows to queue them, **Shift-click** to queue a whole range,
  **Ctrl+A** to queue everything shown, and **Protect** to whitelist the whole queue at once.
- **Dry run:** simulate a removal first. Nothing is sent to Epic.
- **Backups:** a JSON snapshot of your list is saved before every removal run.
- **Restore:** made a mistake? Pick a backup and re-send friend requests to the people you removed.
- **Polite to Epic's servers:** adjustable delay between requests, automatic back-off on
  `429 Too Many Requests`, token refresh, pause / resume / stop.
- Stays signed in between launches, remembers your settings and window position, and checks GitHub for new versions on launch.

<table>
<tr>
<td><img src="docs/modal.png" alt="Confirmation dialog"></td>
<td><img src="docs/restore.png" alt="Restore from backup dialog"></td>
</tr>
<tr>
<td align="center">Every run is confirmed and lists exactly who will be removed</td>
<td align="center">Restore re-sends friend requests from a backup</td>
</tr>
</table>

## How to use

1. Download `FortniteFriendCleaner.exe` from [Releases](https://github.com/zxcozonofficial-dev/FortniteFriendCleaner/releases/latest) and run it.
   Windows SmartScreen may warn because the file is not code-signed: **More info → Run anyway**.
2. Click **Sign in with Epic**, confirm the code on the Epic page that opens, and come back.
3. Lock the friends you want to keep (🔒 column), or rely on starred favorites.
4. Queue people to remove: click rows, Shift-click ranges, or use a filter plus **Select all**.
5. Leave **Dry run** on for a first pass, check the log, then turn it off and press **Remove**.

## Is it safe?

Short answer: **your account details stay between you and Epic, but the tool is unofficial,
so read the warning above.**

| Question | Answer |
| --- | --- |
| Does it ask for my password? | No. Login happens on Epic's own website using the standard *device code* flow. The app only receives a session token. |
| Where does my data go? | Only to Epic's servers (`account-public-service-prod.ol.epicgames.com`, `friends-public-service-prod.ol.epicgames.com`) and one anonymous request to GitHub to check for updates. No analytics, no telemetry, no third-party servers. |
| Is my login saved? | Yes, so you stay signed in between launches. The app asks Epic for a *device auth* credential and stores it in `session.dat`, encrypted with Windows DPAPI: only your Windows user on this PC can decrypt it. **Sign out** deletes the file and revokes the credential at Epic. |
| What is stored on disk? | `whitelist.json` (protected account IDs), `settings.json`, the encrypted `session.dat`, and `backups/` (your friend list snapshots and CSV exports). |
| Can I get banned? | The app only removes friends and sends friend requests, the same actions the game offers. Nobody can promise how Epic treats unofficial clients; use the default delay or slower. |
| Can I verify the `.exe`? | Yes. Releases are built by [GitHub Actions](.github/workflows/release.yml) straight from this source, with a SHA-256 checksum attached. You can also build it yourself (below). |

## FAQ

**Can a removal be undone?**
Not on Epic's side. **Restore** re-sends a friend request to the people in a backup;
each person has to accept it again.

**Where are my files?**
Next to the `.exe` (portable mode). If that folder is not writable, for example inside
`Program Files`, the app uses `%APPDATA%\FortniteFriendCleaner` instead. The **Backups**
button opens the right folder.

**It says "429 rate limit" every few dozen removals.**
That is Epic's own limit per account, enforced on their servers; no client can skip it.
The app waits exactly as long as Epic asks (or backs off if Epic gives no time) and then
continues by itself, so you can leave a big run unattended. Restore always waits at least
600 ms between friend requests.

**Login stopped working.**
Epic probably changed or disabled the internal client this app relies on. Check
[Releases](https://github.com/zxcozonofficial-dev/FortniteFriendCleaner/releases) for an
update or open an issue.

**Why Windows only?**
The app is native Windows (Rust + egui) with a custom window frame. The code is mostly
portable, but only Windows builds are published and tested.

## Build from source

Requires Rust 1.85+ with the MSVC toolchain:

```powershell
cargo build --release
```

The executable is written to `target\release\FortniteFriendCleaner.exe`.
Run the tests with `cargo test`.

Releases: bump `version` in `Cargo.toml`, then push a matching tag (for example `v1.0.1`).
GitHub Actions builds, tests and publishes the release with the `.exe` and its checksum.

## License

[MIT](LICENSE). Fortnite and Epic Games are trademarks of Epic Games, Inc.
This project is not affiliated with Epic Games.
