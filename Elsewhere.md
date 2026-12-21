# Elsewhere

**One workspace, one folder on each participating computer.** Pick an ordinary folder on each machine. Save something in any of them. Elsewhere keeps the others up to date and tells you when you can switch machines. Repeat for as many independent workspaces as you need.

This is a product proposal for people who own several computers. The first version assumes the same person controls every device. All performance figures below are targets to test.

## The workspace is the unit of sync

| Workspace | Windows PC | MacBook | Linux PC |
| --- | --- | --- | --- |
| **Studio** | `D:\A` | `~/B` | `/home/me/C` |
| **Research** | `D:\Research` | `~/Sources` | No access |

Read each row across. All three Studio folders are peers. The two Research folders form a separate group. The Windows PC and MacBook can participate in both without mixing their contents. A file named `plan.txt` can exist independently in each workspace.

- Each active workspace has at least two member devices. Exactly one local folder represents that workspace on each member. An invitation awaiting a folder is pending. Offline members remain members.
- To sync another folder on the same machine, create another workspace. To change an existing folder's location, use **Relocate** and verify the new path. The old path does not become a second member.
- Each workspace has its own members, exclusions, version history, pause state, conflicts and progress. Removing a computer from Studio leaves Research alone. Removing a computer from the trusted device list revokes its access to every workspace once the remaining peers receive the revocation. Copies already downloaded remain on that computer.
- For the first release, reject reused and overlapping roots on the same computer, including aliases of the same physical folder. This prevents one workspace from accidentally publishing another's files.
- Store one binding per `(workspace ID, device ID)` and identify changes by `(workspace ID, relative path)`. Keep each absolute path local. The UI can label other devices by name without disclosing their full directory paths.

## The moment worth building for

I'm copying a shoot from my Windows desktop. There are thousands of photos and 48 GB of video. Halfway through, I save a tiny file called `shot-list.txt`. I need that list on my MacBook now. I can wait for the video.

The list moves ahead of the bulk work. I click the tray icon and see **“shot-list.txt is on MacBook. Video is still transferring.”** I can leave with the list or choose **Tell me when Studio is ready on MacBook**. My sleeping Linux machine doesn't hold up either choice.

That distinction between one file, a folder and a particular destination is the product's most useful feature.

## First run

1. **Link a device.** Choose a friendly name. Open a short-lived, single-use invitation on the second machine by pasting it or scanning a QR code. Check the matching words on both screens and approve. Nearby discovery can suggest a device. It cannot grant access.
2. **Create a workspace.** On Windows, select `D:\A`, name the workspace **Studio** and invite MacBook and Linux. On each receiving computer, accept the workspace and pick one local path, such as `~/B` and `/home/me/C`. Each computer controls its own path. Pairing alone exposes no files.
3. **Preview the first merge.** Apply exclusions before offering files. Show how many items will be added in each direction, how much space is needed, which names cannot travel and which paths conflict. Merge unique items, reuse identical files, preserve differing copies and treat an empty destination as a new member. Never infer a deletion from a first scan.
4. **Work normally.** Use Finder, Explorer, a terminal or an editor. Closing the settings window leaves sync running. Pause, quit and unlink are separate actions. Unlinking leaves local files in place.

For example, `D:\A\art\cover.png` becomes `~/B/art/cover.png` and `/home/me/C/art/cover.png`. Research stays untouched. Any authorized Studio member with the right version can supply it to another Studio member, even if the originating machine has gone to sleep.

## What counts as synced

After connected devices finish exchanging changes, they should agree on the relative names, directory structure, empty folders and file bytes of every included, portable item. They can have different absolute paths, local permissions, owners and ignored content. No line-ending conversion. No claim of simultaneous, all-or-nothing updates across a whole folder.

| What happens | What Elsewhere does |
| --- | --- |
| Create a zero-byte file | Send the name, type and version. The receiver creates an actual empty file and confirms it. No content blocks are needed. |
| Save while an editor is still writing | Combine repeated events for that path, check that the source version stayed stable and retry if it changed. Treat temporary-file replacement as a normal save. |
| Rename a large file | Reuse a matching local copy on the target when safe. Fall back to transferring missing data if identity is uncertain. |
| Disconnect during a transfer | Keep verified partial data. Resume missing blocks for the same version. Keep the previous complete file visible until its replacement is ready. |
| Edit the same file on two disconnected machines | Detect independent versions, preserve both, and show their device names. Offer **Compare**, **Keep both** or **Choose version**. A wrong system clock must never decide which work disappears. |
| Delete while another device edits | Keep the edited version recoverable and surface the conflict. Record known deletions so an old laptop cannot silently bring them back. |
| Lose access to a folder or unplug a drive | Pause that folder. Verify the root and volume before continuing. A failed scan cannot authorize a deletion. |
| Delete hundreds of files unexpectedly | Stop propagation before applying the batch elsewhere. Show the source device, count and a sample. Offer **Review changes** and **Keep paused**. |
| Run out of space or hit a locked file | Keep the old file intact. Retry transient failures with backoff, continue independent work and identify the blocked item. |

Keep a size-limited recovery area outside the shared tree for files about to be replaced or deleted by incoming changes. Show its retention and disk use. Local changes that were never captured may be unrecoverable. **Sync can spread mistakes. Keep a separate backup.**

### The meaning of “ready”

Record a receipt only after the destination has verified and installed the requested version and committed its local state. A network send or a healthy connection is insufficient. A new save invalidates the previous “current” status. While disconnected, show **Last confirmed** with a time.

For **Tell me when ready**, track the selected file or the changes known for that folder at the time of the request. Recheck for newer or conflicting versions before reporting success. If more work arrived, say **“Your selected changes reached MacBook. 3 newer files are pending.”** Avoid a blanket “safe to shut down” promise.

If the only computer with new bytes sleeps before sending them, the others must wait. An encrypted network relay forwards live traffic. For laptops that rarely overlap online, let a trusted always-on desktop or NAS join as another full member. Hosted storage can wait.

## Exclusions people can predict

Start with one shared `.ignore` per workspace, stored at the root of each member's folder. Match paths relative to that root with forward slashes on every OS. Support comments, directory patterns, wildcards and negation with [Git's pattern rules](https://git-scm.com/docs/gitignore). Within that file, the last applicable rule wins. An excluded parent must be traversable for an exception below it to take effect.

```gitignore
# Local build output
target/
node_modules/
*.tmp
*.log
!keep.log
```

Use Rust's [GitignoreBuilder](https://docs.rs/ignore/latest/ignore/gitignore/struct.GitignoreBuilder.html) with explicit inputs. Avoid inheriting a user's global Git settings or silently excluding all dotfiles. Offer **Why was this skipped?** with the matching rule and line number. Verify matching against Git fixtures on all three platforms.

- Exchange the rule version before data during initial sync and reconnection. Hold affected transfers on a rule conflict or parse error. An offline machine cannot know about a rule it has not received.
- A new exclusion stops future syncing of matching paths. Existing copies stay where they are. Removing an exclusion previews newly included files and treats independent differences as conflicts.
- Ignore rules are convenient filters. A peer with write access could change them. Require local approval for rules that would expose previously excluded local data. Keep sensitive files outside the share or protect them with a local exclusion that peers cannot relax.

## Cross-platform boundaries

Preflight names against the actual destination. Linux may allow `Readme` and `README` side by side while a destination volume treats them as one name. [Windows reserves names such as NUL.txt](https://learn.microsoft.com/en-us/windows/win32/fileio/naming-a-file). Detect equivalent Unicode spellings, invalid characters and path length limits. Explain the problem and offer a rename at the source. Continue syncing unaffected files.

Start with ordinary local files and directories. Reject absolute and escaping remote paths. Never follow an untrusted symlink or junction outside the chosen root. Flag unsupported special files and overlapping roots before starting. Defer symlink replication, ownership, access-control lists, extended attributes, network mounts and cloud placeholders. Warn about live databases, virtual machine disks and repositories with active internal state. Copying their files individually can capture an inconsistent application state.

## What lives in the tray

Show a quiet icon when current, a transfer indicator while working, and an attention state for problems. Opening it shows one row per workspace. Expand a row to see destination receipts, current transfer progress and quick actions. Always offer a regular window on desktops where a tray is unavailable.

| Moment | Surface and wording |
| --- | --- |
| Normal saves, sleep and wake | No desktop alert. Keep a short local history grouped by folder. |
| A requested handoff finishes | One notification. “Studio is ready on MacBook.” Open details. |
| New pairing or folder invitation | “MacBook wants to link.” Review the device and folder before granting access. |
| Conflicting edits | “Two versions of shot-list.txt were saved. Both are kept.” Review copies. |
| A destructive batch | “418 deletions from Desk PC are on hold.” Review changes. |
| A persistent blocker | “Studio needs 3 GB more on MacBook.” Show the device, path and remedy. |

Group repeated issues. Keep filenames out of lock-screen notifications by default. Put **Open folder**, **Pause for an hour**, **Transfer now** and **Notify when ready** in the tray. Consider a pinned single-folder widget only if users keep reopening the tray to check the same destination.

## Engineering direction

Run a small per-user Rust process at login, with the window created on demand. [Tauri's tray API](https://v2.tauri.app/learn/system-tray/) is one option for a Rust-backed desktop interface. The sync engine should also run without a window so it can be tested independently and eventually run on a home server.

| Layer | First choice and reason |
| --- | --- |
| Device connection | Evaluate [iroh](https://docs.rs/iroh/latest/iroh/) for authenticated, encrypted QUIC streams with direct connections and relay fallback. Enforce device and folder permissions in Elsewhere. Budget for relay bandwidth and disclose network metadata. |
| File discovery | Use [notify](https://docs.rs/notify/latest/notify/) for OS events. Reconcile a disk-backed index on startup, after sleep, on [lost events](https://docs.rs/notify/latest/notify/struct.Event.html#method.need_rescan) and periodically at low priority. |
| Change tracking | Use SQLite for paths, per-device version counters, deletion records, pending transfers and receipts. Compare version histories to distinguish a later edit from a concurrent one. [Syncthing's protocol](https://docs.syncthing.net/specs/bep-v1.html) is a useful reference. |
| Installation | Stage on the destination volume, verify bytes, recheck that the local file hasn't changed, then use the platform's safe replace operation. Recover interrupted work from a journal. A received write must not echo back as a fresh edit. |

**Benchmark before committing to a custom engine.** [Syncthing exposes a local REST API](https://docs.syncthing.net/dev/rest.html) and already handles [block reuse, scanning and conflicts](https://docs.syncthing.net/users/syncing.html). A Rust interface controlling it would be a fast way to test the experience. Measure with tuned watcher settings. Its [local, first-match .stignore](https://docs.syncthing.net/users/ignoring.html) differs from the shared Git-style rules above. Check those semantics, latency under load and destination confirmations before choosing it as the shipping engine.

### Speed without constant work

- Keep active peer connections available. Reserve some disk, CPU and network capacity for new edits. A giant import must not fill every queue. Guarantee progress for bulk work too.
- Walk big trees incrementally. Batch small entries and their bytes so a round trip is not required per file. Start sending completed files while discovery continues.
- Stream large files in bounded, verified blocks. Reuse known blocks and resume interrupted versions. Avoid reading a whole movie into RAM or recompressing already compressed media by default.
- Bound queued bytes, worker count and index cache. Spill pending jobs to disk. On battery, reduce bulk concurrency and defer optional maintenance. Let **Transfer now** override the limit for the current task. Measure energy per completed transfer, since running slower can also keep a laptop awake longer.

## First proof and release gates

1. **Prove the experience on two machines.** Use disposable folders and connected peers. Start a mixed import, create an empty file midway and measure time until the second device confirms local installation. Interrupt and resume the import.
2. **Prove safety on three machines.** Add the third OS. Test offline edits, late deletes, app crashes, duplicate events, unavailable drives, a full disk, case collisions, ignored paths and an old laptop returning. Compare included paths and bytes after convergence and verify recovery copies.
3. **Ship a small desktop beta.** Include pairing and revocation, first-merge preview, two-way sync, exclusions, restart recovery, reviewable conflicts and deletions, and a tray. Defer public links, mobile clients, hosted storage, live document collaboration and a full VPN.

| Test | Proposed acceptance criterion |
| --- | --- |
| Empty file on an established, healthy LAN connection | At least 95 of 100 trials confirmed by both receiving peers within 500 ms of the source closing the file. Measure wake-up and relay paths separately. |
| Small edit during 100,000 small files and a 20 GB transfer | Target a 95th percentile below one second for the edit. Verify the import continues and all bytes eventually match. |
| Interrupt the big file near the end | Resume missing blocks without exposing a partial destination or retransmitting the entire unchanged file. |
| Laptop at idle, then under load | Compare idle CPU, wakeups, memory, disk reads, throughput and watt-hours against sync disabled and a tuned Syncthing run on the same machines. Repeat on battery and AC with the window closed. |
| Two simultaneous workspaces | Edit identically named files in both. Only the correct peers receive the changes. Pause Studio and verify Research continues. Reject a second local root in Studio and confirm Linux receives no Research listings or bytes. |
| Fault injection | No silent overwrites, no deletes from an unavailable root, no writes outside a share and no false success receipts. |

The first design question to settle with real use is how often the computers are awake together. If they rarely overlap, simplify adding an always-on member before investing in more interface features.
