# Sync, bite B0: the link and the merge library

2026-12-26. Two questions from `docs/design/sync.md`: does `iroh` work from an iPhone app, and which merge library?

**Verdict: iroh works from an iPhone app in the simulator; adopt it for B4 and B6. Use Automerge for merging.**

## iroh 1.7

`link.sh` starts a program on the Mac, then runs three tests in a small app in the iPhone simulator.

| Test | Result |
|---|---|
| Direct, with every relay turned off | connects in 2.5 ms, 65 MB/s |
| Only through a relay we run ourselves | connects in 17 ms, 46 MB/s |
| Another device's key at the right address | refused |

- **No outside server was used.** Relays are off or our own, addresses are handed over by us, and iroh's public lookup is not set up. Morph must keep it that way: iroh's usual setup (`presets::N0`) uses its makers' servers, `presets::Minimal` doesn't.
- **Size:** 7.6 MB in the app, 3.5 MB compressed. That's the whole test app, which is nothing else.
- **It builds for a real iPhone** (`aarch64-apple-ios`). It needs `-lresolv` when linking.
- The simulator is on the same machine, so the speeds only show that nothing is badly wrong.

**Not tested:** a real iPhone, two networks, a router in between, moving from Wi-Fi to mobile data, battery, and iOS's question about devices on the local network. B6 needs the real phone for those.

## The merge library

The same work in each: type 50,000 characters into one note with deletions, save it, load it, merge 2,000 edits made elsewhere; and 1,000 small items the size of a morph. `merge/` has the code. One run on a busy machine, so read the times as sizes of ten.

| | Automerge 0.13 | Loro 1.21 | Yrs 0.28 |
|---|---|---|---|
| Added to a program | 1.8 MB | 2.9 MB | **0.3 MB** |
| 50,000 edits | 441 ms | **12 ms** | 137 ms |
| Saved, for 40 KB of text | **37 KB** | 76 KB | 127 KB |
| Load it | 14 ms | **0.2 ms** | 0.8 ms |
| Merge 2,000 edits | 28 ms | 0.6 ms | **0.1 ms** |
| Sent for that merge | 84 KB | **2.4 KB** | 8.6 KB |
| A small item | 215 bytes | 341 bytes | **93 bytes** |
| Load 1,000 of them | 19 ms | 4.7 ms | **1.5 ms** |

All three are MIT.

**Why Automerge, though it's the slowest:** the design decides more than the speed does.
- "The later one wins, and the other stays in the history" needs both values and when each was made. Automerge gives every value set at once (`get_all`), and each change carries its time and its device. It also lets us open the document as it was after any change, which is the morph's history. I didn't check how much of this the other two offer; Automerge's was enough to build B1 on.
- A change is a sealed unit with a hash and the changes it builds on. That is what B2 signs, numbers and passes along.
- 441 ms is for 50,000 edits. One edit is about 0.01 ms.

**Its price:** 84 KB to send 2,000 edits, where the others need 2 to 9. I don't know why yet, and a phone on mobile data would notice; find out before notes (B7). If a year of notes is slow on the phone, look at Loro for notes only: each item is its own document, so kinds can differ.

## For the bites that follow

- B1 is built on this (`crates/sync`).
- B4: `Endpoint::builder(presets::Minimal)`, `RelayMode::Disabled` or our own.
- B6: the C interface in `link/src/lib.rs` is two functions, and Swift calls it directly.
