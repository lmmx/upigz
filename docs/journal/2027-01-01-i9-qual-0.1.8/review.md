# Independent review of the three changes' source and recipe

**1 January 2027 · by the thread that ships 0.1.7, which wrote none of it.** First read at `b2ca02d2f210a82677e554e7a57dfb4c7450599f`, and the
change to it at `ed533bc1820f45c40be3067cbf1235d65d9d0c3e`. **PROCEED for both, once 0.1.7 is decided.**

## Source: PROCEED, no defect found

`src` is tree `58f33bba4e334a5f712b4d1214b27c05ca4faeb7`: pull requests 106, 107 and 110 on 0.1.7's candidate, `58d14178`. Each was reviewed alone before. This is about them together.

- **Where they meet:** 106 acts from 20 workers up, 110 at two or where there is room for only one more thread, and 107 before decoding starts. 107 asks for room as the decoder does, and gives it back.
- **The crate's tests pass** on the combined source.
- **1,983 random files,** about a third damaged, gave the same output and errors as 0.1.7's candidate, for the combination and each source without one change.
- **128 launches under limits on address space,** made to see 20 processors, ended as 0.1.7's candidate did, each time.
- **Each patch takes out its own change and nothing else.** Each source without one change was rebuilt from the other two pull requests' own diffs, and differs only in where one test stands.

## Recipe: PROCEED, after one fault was repaired

**The fault:** a source that wasn't timed in a cell was given the candidate's figure there, also where the change it lacks does run. On made-up results, one change that was 20% slower in only the `cold` cells,
or only on small members, refused all three. The registration says that one change doesn't block the others. Those cells now time the source without the change, and a test makes each change slow in each of its cells in turn.

Also repaired: one page of a file left in the cache ended the whole run. Now only the `cold` cells are lost.

**Before the freeze,** only the published base's pins and 107's restated forecast should change. Anything else needs another look.

## Limits

One shared virtual machine with 4 processors. No times were measured in this review, and nothing ran on a Mac.
