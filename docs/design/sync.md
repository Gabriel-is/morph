# Design: the same Morph on every device (sync)

Status: **decided 2026-12-27; bite B1 is written.** Gabe's answers are at the end. Builds on the iPhone spike (`lab/iphone/FINDING.md` on branch `lab/iphone`) and on two of Gabe's earlier decisions: sync goes **peer to peer**, with no relay of ours carrying traffic (2026-12-13), and the iPhone gets **a native app** (2026-12-24).

## Scope and success
You change how a site looks on one computer, and your phone shows it that way too. The same goes for notes, tab groups and the tabs you had open, across an iPhone and two or more computers.

- **Carried:** morphs (looks, layouts, remixes), notes and research trails, tab groups and tucked-away tabs, open tabs, browsing history, saved views, bookmarks, settings.
- **Never carried:** cookies and sign-ins, anything from a private window, and anything that would weaken a device's safety (see "What stays on the device").
- **Passwords:** not in this sync, in any form. See decision 6.
- **Success:**
  - two devices change different things while apart, meet, and end up the same, with nothing lost;
  - whoever carries or stores the data can't read it, and a test looks for known text in what they hold;
  - a removed device can't read anything written by a device that knows of the removal;
  - Morph works fully with no connection at all.
- **Out of scope:** sharing a morph with other people, several people in one session, driving a computer's tab from the phone. The last section says what they can reuse.

## Decisions

### 1. How changes travel
The 2026-12-13 decision says peer to peer, with none of our servers in between. That leaves one hard case: **what happens when two devices are never awake together.** iOS suspends an app soon after you leave it, so a phone and a laptop will often miss each other.

| Option | Notes |
|---|---|
| (a) Peer to peer only | No server to run, pay for or trust. Works well if one computer is always on: it holds the changes for the others. Without one, devices can go days without meeting. |
| (b) A blind mailbox on our server | Always works. We'd run it and pay for it, and it learns when each device syncs, from which address, and how much. |
| (c) iCloud | No server of ours, but Apple only: no Windows. |
| (d) **Peer to peer first, with the mailbox as an optional extra later** | Changes are sealed before they leave a device, so the route doesn't matter and either one can carry them. |

**Choice: (d).** Start with peer to peer, where an always-on computer passes changes along. The unreadable mailbox comes only when other people use Morph. Two devices behind strict routers can't connect directly even when both are awake. Until the mailbox exists they wait for a device both can reach; whether a relay run by someone else may pass their sealed traffic is still open (see the end).

A library to try first: `iroh` (Rust; MIT or Apache-2.0). It connects devices by public key, finds a direct route where it can and otherwise uses a relay that can't read the traffic. The relay can be self-hosted. Its use from an iPhone app is unproven here; bite B0 checks it.

### 2. What a change is, and two edits at once
| Option | Notes |
|---|---|
| (a) Sync whole files, latest wins | Simple, and loses work: a note edited on two devices keeps one version. |
| (b) Our own merge rules per kind | Full control, and years of subtle bugs in text merging. |
| (c) **A proven merge library (a CRDT), one small document per item** | Edits made apart merge the same way on every device, in any order. Several people editing one morph would need the same thing. |

**Proposed: (c),** in a shared Rust crate so the Mac, Windows and the iPhone run the same code. Candidates are Automerge, Loro and Yrs. B0 picks one by size on the phone, speed on a year of notes, licence and how well it works from Swift.

A merge without errors can still be a bad result, so each kind has its own rule:

| Kind | One item is | Two devices edit at once |
|---|---|---|
| **Morph** | one site's list of changes | Changes added on both are both kept, in a fixed order. The same change edited on both: the later one wins, and the other stays in the morph's history, one tap away. |
| **Note** | one note, with its source link | Text merges, letter by letter. |
| **Research trail** | a list that only grows | Both kept, in time order. |
| **Browsing history** | one day on one device, written only by that device | Can't happen. Clearing is its own kind of change: see 2b. |
| **Open tabs** | one list per device, written only by that device | Can't happen. Others see "On your Mac" and open what they want. |
| **Tab group, tucked tabs** | one group; each tab in it is an entry | Tabs added on both are both there. A tab moved to two groups lands in the later one. A group deleted here and added to there comes back, with the added tab. |
| **Saved view** | one view, like a morph | As a morph. |
| **Bookmark** | one bookmark or folder | As a tab in a group. A folder can't end up inside itself: the later move is dropped. |
| **Setting** | one setting | The later one wins. |

"Later" uses a clock that combines the time with a counter, so one device with a wrong clock can't win forever. A change's time is part of the change and is never rewritten on arrival, or two devices could disagree about which is later. One dated more than a day ahead isn't taken, and the window says that device's clock is wrong. Once its clock is right, that device makes the change again with a proper time.

**A merged morph can get too big.** `crates/lens` refuses one with more than 50 steps. If merging passes that, every device keeps using the version with the later change, keeps the other in history, and asks you to choose.

**Deleting** leaves a marker, so an old copy can't bring the item back. The marker stays when the item is made again, and hides everything from before it. Only an edit made later on a device that hadn't heard keeps what that device still had. Markers are dropped once every paired device has seen them. A device not seen for 90 days stops counting; if it returns, it starts from a fresh copy, and anything it changed meanwhile is shown to you, not merged silently.

### 2b. Browsing history
Gabe decided on 2026-12-27 that it syncs. It's the most private list Morph has, and by far the fastest growing, so it gets rules of its own.

- **What an entry holds:** the address, the title and the time. Nothing about what you did on the page. Known one-time parameters are removed first, and "don't sync this site" covers history too.
- **Never:** private windows, or pages only an agent opened off-screen.
- **Kept 90 days,** as on each device today, then dropped everywhere.
- **Clearing works everywhere.** Clearing an hour, a site or everything sends a "cleared" change. Each device erases what it covers, and refuses late arrivals from before it. A device that's off erases when it's next on, and the window says which ones haven't yet. An erased entry isn't kept in any item's history, unlike a morph's.
- **Sealed copies must become useless too,** since a carrier may keep everything it ever passed on. So history isn't sealed with the vault key, or with any key that once travelled sealed under it: whoever kept both could open them later. Each week has a key of its own, made on the devices from a chain that only runs forwards. When a week expires or is cleared, every device forgets its key, and what's left of a partly cleared week is sealed again under a new one.
  **To settle before B5b:** how a new device, a removal or the recovery code hands over these keys without leaving a carrier something a device could still open afterwards.
- **Timing gives you away.** A change per page would tell a carrier when you browse. History goes in batches of a fixed size, at set times or along with other changes, never page by page.
- **A switch per device,** "Share this device's history", on by default. Turning it off offers to erase what it already shared.
- **Encrypted while the phone is locked,** and left out of backups, like the phone's own history today.
- **Agents** can't read it through the bridge.

### 3. What a tucked-away tab holds
Each tab in a group is an address, a title, a scroll position and the addresses behind its Back button. That's enough to reopen it on any device. **You may have to sign in again there,** because sign-ins don't travel. WebKit's and Chromium's own saved page state can't be read by each other, so it stays on the device as a shortcut, for the device that made it.

Addresses can hold secrets (reset links, one-time sign-in links). Known one-time parameters are removed before syncing, and there's a "don't sync this site" switch. That won't catch all of them; encryption covers the rest.

### 4. Keys
Nothing home-made: standard parts, used the usual way.

- **One random vault key** seals everything. Each change is encrypted (XChaCha20-Poly1305) and signed by the device that made it (Ed25519). Each device numbers its changes, and each one names the one before, so a carrier that drops, repeats or reorders changes is noticed.
- **Adding a device:** the computer shows a code, the phone scans it. The code holds the computer's public key and a one-time secret that expires in minutes. The two connect directly, both show the same short number, and the person confirms on the computer. Then the vault key is sent, sealed to the new device's key (HPKE).
- **Keys live in the Keychain** of each device, marked never to leave it. Windows uses its own equivalent.
- **Removing a device** makes a new vault key, given to every device that stays. The removed one keeps what it already had; nothing can take that back, and the window says so.
- **Who's in the vault** is a list of signed entries, "added" and "removed", that syncs like everything else. Each entry is signed by a device that was in the vault at the time, and shown on every device.
  - A removal names the last change accepted from the removed device. Anything numbered after that is refused, whoever carries it. If a device already took such a change, it makes the item again from the changes that are allowed.
  - A device that hasn't heard of a removal yet still seals with the old key, and the removed one can read that. The window shows which devices don't know yet.
  - A device that stays but was offline during the removal seals its waiting changes again with the new key before sending them, so nothing it did is lost.
  - Removals win over additions made at the same time. If two devices remove each other while apart, both are out, and the person pairs again whichever they want. So a stolen phone can answer its removal by removing your computer, but it's out itself and gains nothing to read. Your computer keeps all its data and can start a new vault.
  - If two new vault keys were made while apart, the devices that remain after both removals make one more, and use that.
- **All devices lost:** a printed recovery code opens the vault again, if you chose to make one. Morph offers it when you pair the first device, and it's **off unless you turn it on**, because whoever finds it can read everything they can also get a copy of. Making a new code ends the old one.

| Option for pairing | Notes |
|---|---|
| (a) **Scan a code, confirm on the computer** | No account, nothing to remember, and someone in the middle can't fake it. |
| (b) An account with a password | Familiar, but the password becomes the weak point, and we'd run accounts. |
| (c) A key derived from Garden (per-site identities, a separate project) | Fits later. One lost master would open everything, so it needs its own design. |

**Choice: (a).**

### 5. What stays on the device
A synced setting must never be a way around a question Morph asks the person. So settings sync only if they're on a list in the code, which today has one entry, `theme`. These never join it, and arrive ignored if some other version sends them:
- tracking exceptions and any setting that lowers blocking. An exception is typed by the person in the window (H4 in `tracking.md`);
- which agents may control Morph (`security.md`, decision 1);
- "keep me signed in" choices, since the cookies they protect don't travel;
- file paths, window sizes and other facts about one machine.

**A morph kept on one device is kept on all.** The click on "Keep it" was the person's, and the change is signed by a device they paired. Each device still checks it as if it were new (`crates/lens`), because a paired device can be hacked.

### 6. Passwords
| Option | Notes |
|---|---|
| (a) Put them in this sync, sealed like the rest | Works everywhere, but one mistake here exposes everything at once. |
| (b) **Leave them to each system for now** | On the iPhone, Apple's own password filling. On the computer, Morph's existing store, filled by the CSV import. Two lists that can drift apart. |
| (c) Store Morph's passwords in iCloud Keychain | Apple keeps them end-to-end encrypted. No Windows, and Morph on the Mac would have to stop using Chromium's store. |

**Choice: (b),** until Morph's password manager gets its own design. Two things need checking on a real phone first: whether Apple's password filling works in Morph without Apple's browser approval, and passkeys, which an Apple engineer says need that approval. Whatever comes later, passwords get their own key and their own review, and never travel unencrypted.

## How it fits together
- **`crates/sync`** (new): items, merging, sealing, the queue of changes still to send. No networking, so all of it can be tested without any.
- **Carriers**, behind one small interface (`send`, `receive`, `what do you have?`): peer to peer first, the mailbox later, and an in-memory one for tests.
- **Storage:** `<profile>/sync/`, owner only. Morphs stay the plain files they are today (`<profile>/lenses/<site>.json`), written from the synced copy. A file edited by hand is picked up as a change.
- **In the window:** "Synced 2 min ago" per device, add and remove a device, what arrived, and undo for a morph that changed.
- **Agents** can read and add notes through the bridge, marked as written by an agent. They can't pair, remove or read keys.

## When things go wrong
| Case | What happens |
|---|---|
| No connection for weeks | Everything works. Changes wait and merge later. |
| The phone app is closed | It catches up when opened. iOS may allow a short refresh now and then; nothing depends on it. |
| Devices run different Morph versions | A kind or field a device doesn't know is kept and passed on untouched, never dropped. |
| A damaged or unsigned change | Refused and named in the log. The sender is asked for it again. |
| The disk is full | Nothing is acknowledged until it's saved, so the sender keeps it. |
| A huge note or a runaway agent | A size limit per item and per day, with a message. The other items go on. |
| Phone and computer add the same morph while apart | Both sets of changes are kept. If the page comes out unreadable, the existing contrast check says so, and history has both versions. |

## Red team
- **The carrier is hostile.** It can't read or forge changes. It can hold them back: the numbering shows gaps, and each device says when it last heard from the others. It still sees when, from where and how much. Sizes are rounded up; the rest is the price of (b) and (d), and must be said plainly to users.
- **A stolen, unlocked phone** can read what's synced, and with history that means 90 days of browsing on every device that shares it. Remove it from another device; the next changes are out of its reach. An optional Face ID lock for notes is worth a bite.
- **A hacked paired device** can write anything. So arriving morphs are checked like new ones, safety settings don't sync, links open only as `http` or `https`, and history can put things back. It could also add or remove devices; that can't be prevented, but every device shows it, and the person can start a new vault from one they trust.
- **A page's text saved in a note, then read by an agent,** can carry planted instructions. Notes keep where each part came from, and the bridge marks web text as untrusted, as snapshots already do.
- **Someone photographs the pairing code.** It works once, for minutes, and the short number has to match on both screens before the person confirms.
- **An old copy is played back** to undo a removal or a delete. Devices refuse a change they've already had, and any from a removed device beyond the last number its removal allows.
- **We're wrong about the cryptography.** Known libraries only, and an outside review before anyone but Gabe uses it. That may cost money, so it's his call when the time comes.

## Tests
- **Merging:** three pretend devices, thousands of random edits, splits and orders. All must end up identical, with no edit missing. Each row of the table above gets its own test, and so do a wrong clock and a morph that grows past the limit.
- **Blindness:** put known words in every kind of item, then search everything the carrier and the network saw. The control run, with sealing off, must find them.
- **Hostile carrier:** drop, repeat, reorder, corrupt and replay changes. Each is noticed.
- **Removal:** a removed device with every sealed change still can't read the later ones. A device that was offline during the removal loses nothing. Two devices removing each other, and two new keys made apart, end in one agreed list.
- **History:** clear a site on one device while another is off: when it's back, the site is gone from both, and an old copy played back doesn't return it. With everything a carrier ever passed on and every key any device still has, the cleared pages can't be opened. A private window's pages never appear. Watching when and how much is sent doesn't show when pages were opened.
- **Coming back late:** a device returns after 90 days, and a kind this version doesn't know passes through a removal and a new key unharmed.
- **A stolen phone fights back:** it removes the computer that removed it. It still can't read anything new, and the computer loses nothing.
- **Safety:** a hacked device sends a tracking exception, an agent approval and a morph with a script. None takes effect.
- **End to end:** Morph on the Mac and the app in the simulator: keep a morph on one, see it on the other before the page first draws.

## Bites (each at most half a day, one PR, own test)
0. **B0, lab:** pick the merge library and try `iroh` between the Mac and the iPhone simulator. Ends in a finding, not code.
1. **B1:** `crates/sync`: items, clock, merging, for morphs and settings. In memory only.
2. **B2:** sealing, signing, numbering, and the blindness and hostile-carrier tests. Also a rule for a hacked device that tells two others different things under one number: B1 names it, but until it's removed and its changes are left out everywhere, those two can't share that item again. And a rule for edits that were made again after a wrong clock: a device that had already taken the first ones brings them back, so a call that was taken out since, or a forgotten morph, returns. The new ones must say which they replace.
3. **B3:** pairing and removing, first between two Morphs on one Mac.
4. **B4:** peer to peer between two computers, with a computer passing changes on for a third device. **First useful point:** morphs follow you between computers.
5. **B5:** open tabs and tab groups. Then **B5b:** browsing history, with clearing and its own keys in the same bite, never without them.
6. **B6:** the iPhone app joins: pairing by camera, morphs, tabs.
7. **B7:** notes and trails, once their own design exists. Bookmarks. Saved views when that feature is built.
8. **B8:** the mailbox, when other people start using Morph.

Morphs go first because they're small, already files, and the thing no other browser syncs.

## What later ideas can reuse
- **Sharing a morph** is a copy, not sync: only the morph's changes, with no notes, addresses or vault key.
- **Several people in one session:** the same merge library for editing a morph together, but a separate key per room. Guests never get the vault key, and clicking or typing in someone's page isn't a synced item at all.

## Decided by Gabe
1. **A server of ours, or none?** None for now. An always-on computer passes changes along; the unreadable mailbox comes when other people start using Morph.
2. **Does browsing history sync?** **Yes** (2026-12-27). This doc had recommended no. It's sealed like everything else, and no carrier can ever read it. See 2b.
3. **If every device is lost, is there a way back?** Yes, a printed recovery code, off unless you turn it on (2026-12-27).
4. **Passwords on the phone:** left to Apple for now (2026-12-27).

## Still open
- **Whose relay, if any,** may pass sealed traffic between two devices that can't connect directly: one you run yourself, `iroh`'s public ones, or none. It would see addresses and timing, never contents. To settle before B4.
