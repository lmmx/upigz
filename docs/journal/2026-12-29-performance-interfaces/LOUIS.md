# Louis, can we start the next chunk sooner?

**Sometimes we can start the one after it.** That's the interesting result here.

Imagine three people working on consecutive pieces of Wikidata. Each has the instructions for their own piece. Some instructions say “copy from earlier”. The last 32 KiB behind each person is the set of places those instructions can reach across the join.

In one real example, the person working on piece 4 asks for 4,821 places. We can give them 4,658 straight away from a summary of the back half of piece 3. The remaining 163 all come from **one** place that we haven't filled in yet. That one missing byte gets copied into 93,170 places in piece 4. Starting piece 4 with a guess would be a disaster.

Now ask piece 5 what it needs. Its list has 5,989 places. Follow those copies back through the instructions for piece 4. Some end at literals. The rest all land on the part we already know. **Piece 5 can start before piece 4 has its answer.** We left the unknown places unusable and replayed all 6,493,179 bytes exactly. The pieces still have to be checked and delivered in order.

## Why doesn't that settle speed?

Getting a short answer can take a long search. In the main comparison, asking only for the places the neighbour really needed cut the list by 86%. Following those places back through copies still took 84% of the position visits and read every command. Different requests quickly join up and follow the same long paths. The short list mostly saves the short part at the end.

We can stop searching halfway and let ordinary byte decoding supply the remaining answers when it gets there. That really removes work. It also makes people wait for each other. Passing the known answers ahead, as in pieces 3–5, occasionally breaks that chain.

Even giving ourselves perfect foresight, free handoffs and all the instructions already laid out, the useful breaks here were concentrated near the beginning. With a dependency chain limited to a quarter of serial replay, we just managed to halve one kind of work, the position visits. We still read about seven in ten commands backwards. Tighten that limit to a tenth and we can't halve either count. Plus we have to build and keep the instructions and eventually replay every byte.

The old estimate for passing the window itself was about a quarter of one percent of one decode. Making just that step free would barely move the result. The case for this idea would have to be **avoiding the extra pass that copies symbols throughout the file**, or overlapping substantial work that was waiting.

My recommendation is to keep the example and the test, and leave the decoder alone. A useful next invention would have to locate those opportunities cheaply while parsing, before paying for the backwards search. An answer chosen after looking at the entire file is useful for ruling things out. It isn't a scheduling algorithm we can ship.

[Evidence and limits](RESULTS.md) · [Actual two-step replay](tape.rs) · [Checkpoint log](PLAN.md)
