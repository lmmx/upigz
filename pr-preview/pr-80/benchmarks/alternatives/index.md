# Competitor comparison

How fast does each gzip decoder unpack one ordinary gzip file? Each square is upigz's speed against the **fastest other decoder** in that test, given the same number of workers.

**These are upigz 0.1.0's results, not 0.1.3's.** The current release, 0.1.3, will get a [matched rerun](<https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-31-compete-0.1.3/registration.md>) against the same decoders on the same machine, at every worker count from 1 to 20. It hasn't run yet. This page will lead with it once it has. Until then, 0.1.3's own i9 figures are on [Benchmarks](<https://lmmx.github.io/upigz/pr-preview/pr-80/benchmarks/index.md>), beside libdeflate only.

upigz 0.1.0 · Intel Core i9-10900K, 10 cores, 20 threads · 30 December 2026 · [receipt](<https://github.com/lmmx/upigz/blob/879f632d9ed7e9dfacb3c0c161d2f4c6962a6c37/i9-compete-0-1-0/20261230T150616Z.tar.gz>)

Test [**1 worker****0/9 clear leads**16/68 matched wins](<#i9-0-1-0-1>) [**4 workers****4/6 clear leads**18/22 matched wins](<#i9-0-1-0-4>) [**10 workers****7/9 clear leads**28/31 matched wins](<#i9-0-1-0-10>) [**20 workers****7/9 clear leads**28/31 matched wins](<#i9-0-1-0-20>)

CLI end-to-end

Wikidata 268 MB [**−41%****\#6 / 13***vs* gzippy](<#i9-0-1-0-1-cli-wd-256>) [**\+24%****\#1 / 6***vs* rapidgzip-rust](<#i9-0-1-0-4-cli-wd-256>) [**\+72%****\#1 / 6***vs* gzippy](<#i9-0-1-0-10-cli-wd-256>) [**\+39%****\#1 / 6***vs* gzippy](<#i9-0-1-0-20-cli-wd-256>)

Wikidata 1.34 GB [**−42%****\#6 / 6***vs* gzippy](<#i9-0-1-0-1-cli-wd-race>) not run [**\+55%****\#1 / 4***vs* gzippy](<#i9-0-1-0-10-cli-wd-race>) [**\+47%****\#1 / 4***vs* gzippy](<#i9-0-1-0-20-cli-wd-race>)

Silesia 212 MB [**−48%****\#8 / 13***vs* ISA-L](<#i9-0-1-0-1-cli-silesia>) [**−20%****\#4 / 6***vs* rapidgzip](<#i9-0-1-0-4-cli-silesia>) [**−13%****\#3 / 6***vs* rapidgzip](<#i9-0-1-0-10-cli-silesia>) [**−13%****\#3 / 6***vs* gzippy](<#i9-0-1-0-20-cli-silesia>)

Fresh whole output

Wikidata 268 MB [**−29%****\#7 / 10***vs* libdeflate](<#i9-0-1-0-1-fresh-wd-256>) [**\+52%****\#1 / 4***vs* rapidgzip-rust](<#i9-0-1-0-4-fresh-wd-256>) [**\+50%****\#1 / 4***vs* gzippy](<#i9-0-1-0-10-fresh-wd-256>) [**\+40%****\#1 / 4***vs* gzippy](<#i9-0-1-0-20-fresh-wd-256>)

Wikidata 1.34 GB [**−27%****\#5 / 6***vs* libdeflate](<#i9-0-1-0-1-fresh-wd-race>) not run [**\+37%****\#1 / 4***vs* gzippy](<#i9-0-1-0-10-fresh-wd-race>) [**\+38%****\#1 / 4***vs* rapidgzip](<#i9-0-1-0-20-fresh-wd-race>)

Silesia 212 MB [**−40%****\#9 / 10***vs* libdeflate](<#i9-0-1-0-1-fresh-silesia>) [**\+8%****\#1 / 4***vs* rapidgzip](<#i9-0-1-0-4-fresh-silesia>) [**\+0.4%****\#1 / 4***vs* rapidgzip](<#i9-0-1-0-10-fresh-silesia>) [**−2%****\#2 / 4***vs* rapidgzip](<#i9-0-1-0-20-fresh-silesia>)

Bounded streaming

Wikidata 268 MB [**−40%****\#7 / 7***vs* gzippy](<#i9-0-1-0-1-stream-wd-256>) [**\+47%****\#1 / 4***vs* rapidgzip-rust](<#i9-0-1-0-4-stream-wd-256>) [**\+123%****\#1 / 4***vs* gzippy](<#i9-0-1-0-10-stream-wd-256>) [**\+79%****\#1 / 4***vs* gzippy](<#i9-0-1-0-20-stream-wd-256>)

Wikidata 1.34 GB [**−40%****\#5 / 5***vs* gzippy](<#i9-0-1-0-1-stream-wd-race>) not run [**\+119%****\#1 / 4***vs* gzippy](<#i9-0-1-0-10-stream-wd-race>) [**\+107%****\#1 / 4***vs* gzippy](<#i9-0-1-0-20-stream-wd-race>)

Silesia 212 MB [**−46%****\#7 / 7***vs* ISA-L](<#i9-0-1-0-1-stream-silesia>) [**−6%****\#2 / 4***vs* rapidgzip](<#i9-0-1-0-4-stream-silesia>) [**\+11%****\#1 / 4***vs* rapidgzip](<#i9-0-1-0-10-stream-silesia>) [**\+10%****\#1 / 4***vs* rapidgzip](<#i9-0-1-0-20-stream-silesia>)

**\#1 / 6** is upigz's rank among the six decoders measured there. **Grey** means that the measurement can't separate upigz from that rival. A **clear lead** is an interval wholly above the rival, by at least 5% on average. A **matched win** is the same against any one decoder. Select a square for its bars.

With 10 or 20 workers, upigz 0.1.0 clearly leads every Wikidata test. On Silesia, a mix of text, programs and images, rapidgzip and gzippy are ahead from the command line. **With 1 worker, upigz leads nothing:** libdeflate, ISA-L and gzippy are faster in every test they ran.

## Ranked, by requested workers

Decoded GB/s, higher is better. Every bar for one worker count is on the same scale, so any two can be compared. Each decoder keeps its colour throughout. The percentage is against the fastest rival. A decoder with one thread appears once, under 1 worker. None of them reaches what upigz does with 4.

### 1 requested worker upigz clearly leads 0 of 9

#### CLI end-to-end  
Wikidata 268 MB

1. gzippy1.67
2. ISA-L1.65
3. rapidgzip-rust1.47
4. rapidgzip1.34
5. libdeflate1.27
6. upigz0.98**−41%**
7. GNU gzip0.83
8. pigz helpers0.81
9. rust-djinn0.81
10. gzfast0.80
11. gzfast marker-path0.80
12. pigz0.77
13. riptide0.65

#### CLI end-to-end  
Wikidata 1.34 GB

1. gzippy1.77
2. ISA-L1.73
3. rapidgzip-rust1.55
4. rapidgzip1.48
5. libdeflate1.33
6. upigz1.03**−42%**

#### CLI end-to-end  
Silesia 212 MB

1. ISA-L1.12
2. gzippy1.10
3. rapidgzip0.98
4. rapidgzip-rust0.96
5. libdeflate0.90
6. rust-djinn0.64
7. riptide0.59
8. upigz0.58**−48%**
9. gzfast marker-path0.49
10. gzfast0.49
11. pigz helpers0.47
12. GNU gzip0.46
13. pigz0.46

#### Fresh whole output  
Wikidata 268 MB

1. libdeflate1.45
2. gzippy1.23
3. ISA-L1.21
4. zlib-rs1.11
5. rapidgzip-rust1.10
6. zlib-ng1.09
7. upigz1.03**−29%**
8. rapidgzip0.98
9. rust-djinn0.86
10. zune-inflate0.74

#### Fresh whole output  
Wikidata 1.34 GB

1. libdeflate1.49
2. gzippy1.28
3. ISA-L1.24
4. rapidgzip-rust1.14
5. upigz1.09**−27%**
6. rapidgzip1.05

#### Fresh whole output  
Silesia 212 MB

1. libdeflate1.04
2. ISA-L0.91
3. gzippy0.90
4. rapidgzip0.79
5. zlib-rs0.79
6. rapidgzip-rust0.78
7. zlib-ng0.77
8. rust-djinn0.69
9. upigz0.62**−40%**
10. zune-inflate0.56

#### Bounded streaming  
Wikidata 268 MB

1. gzippy1.73
2. ISA-L1.64
3. rapidgzip-rust1.48
4. zlib-rs1.46
5. zlib-ng1.45
6. rapidgzip1.33
7. upigz1.04**−40%**

#### Bounded streaming  
Wikidata 1.34 GB

1. gzippy1.83
2. ISA-L1.71
3. rapidgzip-rust1.56
4. rapidgzip1.46
5. upigz1.09**−40%**

#### Bounded streaming  
Silesia 212 MB

1. ISA-L1.14
2. gzippy1.14
3. rapidgzip1.00
4. rapidgzip-rust0.96
5. zlib-rs0.95
6. zlib-ng0.92
7. upigz0.62**−46%**

### 4 requested workers upigz clearly leads 4 of 6

#### CLI end-to-end  
Wikidata 268 MB

1. upigz2.92**\+24%**
2. rapidgzip-rust2.35
3. rapidgzip1.90
4. gzippy1.66
5. riptide1.32
6. gzfast marker-path0.51

#### CLI end-to-end  
Silesia 212 MB

1. rapidgzip2.11
2. rapidgzip-rust1.81
3. gzippy1.77
4. upigz1.69**−20%**
5. riptide1.09
6. gzfast marker-path0.25

#### Fresh whole output  
Wikidata 268 MB

1. upigz2.79**\+52%**
2. rapidgzip-rust1.83
3. rapidgzip1.70
4. gzippy1.23

#### Fresh whole output  
Silesia 212 MB

1. upigz2.01**\+8%**
2. rapidgzip1.86
3. rapidgzip-rust1.57
4. gzippy1.51

#### Bounded streaming  
Wikidata 268 MB

1. upigz3.55**\+47%**
2. rapidgzip-rust2.42
3. rapidgzip1.93
4. gzippy1.74

#### Bounded streaming  
Silesia 212 MB

1. rapidgzip2.22
2. upigz2.09**−6%**
3. gzippy1.87
4. rapidgzip-rust1.87

### 10 requested workers upigz clearly leads 7 of 9

#### CLI end-to-end  
Wikidata 268 MB

1. upigz5.37**\+72%**
2. gzippy3.12
3. rapidgzip2.71
4. rapidgzip-rust2.60
5. riptide2.08
6. gzfast marker-path0.60

#### CLI end-to-end  
Wikidata 1.34 GB

1. upigz5.99**\+55%**
2. gzippy3.87
3. rapidgzip3.71
4. rapidgzip-rust3.17

#### CLI end-to-end  
Silesia 212 MB

1. rapidgzip3.00
2. gzippy2.90
3. upigz2.60**−13%**
4. rapidgzip-rust2.32
5. riptide1.86
6. gzfast marker-path0.30

#### Fresh whole output  
Wikidata 268 MB

1. upigz2.92**\+50%**
2. gzippy1.95
3. rapidgzip-rust1.80
4. rapidgzip1.79

#### Fresh whole output  
Wikidata 1.34 GB

1. upigz3.11**\+37%**
2. gzippy2.28
3. rapidgzip2.28
4. rapidgzip-rust2.05

#### Fresh whole output  
Silesia 212 MB

1. upigz2.37**\+0.4%**
2. rapidgzip2.36
3. gzippy2.06
4. rapidgzip-rust1.67

#### Bounded streaming  
Wikidata 268 MB

1. upigz7.59**\+123%**
2. gzippy3.40
3. rapidgzip2.83
4. rapidgzip-rust2.72

#### Bounded streaming  
Wikidata 1.34 GB

1. upigz8.70**\+119%**
2. gzippy3.97
3. rapidgzip3.80
4. rapidgzip-rust3.25

#### Bounded streaming  
Silesia 212 MB

1. upigz3.67**\+11%**
2. rapidgzip3.30
3. gzippy3.17
4. rapidgzip-rust2.53

### 20 requested workers upigz clearly leads 7 of 9

#### CLI end-to-end  
Wikidata 268 MB

1. upigz4.87**\+39%**
2. gzippy3.49
3. rapidgzip3.15
4. rapidgzip-rust2.50
5. riptide2.08
6. gzfast marker-path0.57

#### CLI end-to-end  
Wikidata 1.34 GB

1. upigz5.85**\+47%**
2. gzippy3.98
3. rapidgzip3.79
4. rapidgzip-rust3.11

#### CLI end-to-end  
Silesia 212 MB

1. gzippy3.09
2. rapidgzip3.03
3. upigz2.69**−13%**
4. rapidgzip-rust2.41
5. riptide2.07
6. gzfast marker-path0.29

#### Fresh whole output  
Wikidata 268 MB

1. upigz2.70**\+40%**
2. gzippy1.93
3. rapidgzip1.87
4. rapidgzip-rust1.74

#### Fresh whole output  
Wikidata 1.34 GB

1. upigz2.90**\+38%**
2. rapidgzip2.10
3. gzippy2.10
4. rapidgzip-rust2.00

#### Fresh whole output  
Silesia 212 MB

1. rapidgzip2.26
2. upigz2.20**−2%**
3. gzippy1.92
4. rapidgzip-rust1.78

#### Bounded streaming  
Wikidata 268 MB

1. upigz6.83**\+79%**
2. gzippy3.80
3. rapidgzip3.41
4. rapidgzip-rust2.64

#### Bounded streaming  
Wikidata 1.34 GB

1. upigz8.44**\+107%**
2. gzippy4.08
3. rapidgzip3.93
4. rapidgzip-rust3.22

#### Bounded streaming  
Silesia 212 MB

1. upigz3.86**\+10%**
2. rapidgzip3.51
3. gzippy3.39
4. rapidgzip-rust2.60

**Every figure, interval and verdict**

#### CLI end-to-end

| File | Workers | Decoder | GB/s \[95%\] | CPUs | Peak MiB | upigz over it | Verdict on upigz |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Wikidata 268 MB | 1 | gzippy | 1.667 \[1.655, 1.680\] | 1.00 | 24 | 0.591 \[0.582, 0.600\] | behind |
| Wikidata 268 MB | 1 | ISA-L | 1.651 \[1.637, 1.664\] | 1.00 | 4 | 0.596 \[0.588, 0.605\] | behind |
| Wikidata 268 MB | 1 | rapidgzip-rust | 1.471 \[1.458, 1.483\] | 1.00 | 9 | 0.669 \[0.660, 0.679\] | behind |
| Wikidata 268 MB | 1 | rapidgzip | 1.336 \[1.326, 1.347\] | 1.00 | 71 | 0.737 \[0.728, 0.745\] | behind |
| Wikidata 268 MB | 1 | libdeflate | 1.269 \[1.263, 1.276\] | 1.00 | 295 | 0.776 \[0.766, 0.786\] | behind |
| Wikidata 268 MB | 1 | upigz | 0.984 \[0.979, 0.990\] | 1.00 | 50 |  |  |
| Wikidata 268 MB | 1 | GNU gzip | 0.826 \[0.823, 0.829\] | 1.00 | 2 | 1.192 \[1.179, 1.205\] | ahead |
| Wikidata 268 MB | 1 | pigz helpers | 0.813 \[0.812, 0.814\] | 1.28 | 2 | 1.210 \[1.197, 1.223\] | ahead |
| Wikidata 268 MB | 1 | rust-djinn | 0.808 \[0.805, 0.811\] | 1.00 | 297 | 1.218 \[1.204, 1.232\] | ahead |
| Wikidata 268 MB | 1 | gzfast | 0.800 \[0.796, 0.803\] | 1.00 | 12 | 1.231 \[1.214, 1.248\] | ahead |
| Wikidata 268 MB | 1 | gzfast marker-path | 0.796 \[0.792, 0.800\] | 1.00 | 12 | 1.236 \[1.219, 1.253\] | ahead |
| Wikidata 268 MB | 1 | pigz | 0.767 \[0.762, 0.771\] | 1.00 | 2 | 1.284 \[1.269, 1.299\] | ahead |
| Wikidata 268 MB | 1 | riptide | 0.647 \[0.644, 0.650\] | 1.95 | 593 | 1.521 \[1.502, 1.540\] | ahead |
| Wikidata 268 MB | 4 | upigz | 2.921 \[2.909, 2.933\] | 3.31 | 82 |  |  |
| Wikidata 268 MB | 4 | rapidgzip-rust | 2.347 \[2.336, 2.359\] | 3.82 | 163 | 1.244 \[1.232, 1.256\] | ahead |
| Wikidata 268 MB | 4 | rapidgzip | 1.899 \[1.888, 1.910\] | 3.42 | 270 | 1.539 \[1.517, 1.561\] | ahead |
| Wikidata 268 MB | 4 | gzippy | 1.656 \[1.640, 1.672\] | 1.00 | 24 | 1.764 \[1.728, 1.801\] | ahead |
| Wikidata 268 MB | 4 | riptide | 1.317 \[1.313, 1.321\] | 4.25 | 594 | 2.218 \[2.203, 2.233\] | ahead |
| Wikidata 268 MB | 4 | gzfast marker-path | 0.506 \[0.505, 0.507\] | 2.73 | 206 | 5.772 \[5.721, 5.823\] | ahead |
| Wikidata 268 MB | 10 | upigz | 5.371 \[5.316, 5.428\] | 6.53 | 74 |  |  |
| Wikidata 268 MB | 10 | gzippy | 3.122 \[3.073, 3.172\] | 7.64 | 425 | 1.720 \[1.660, 1.783\] | ahead |
| Wikidata 268 MB | 10 | rapidgzip | 2.712 \[2.626, 2.802\] | 6.72 | 489 | 1.980 \[1.858, 2.111\] | ahead |
| Wikidata 268 MB | 10 | rapidgzip-rust | 2.599 \[2.592, 2.607\] | 5.96 | 269 | 2.067 \[2.021, 2.113\] | ahead |
| Wikidata 268 MB | 10 | riptide | 2.079 \[2.044, 2.115\] | 7.47 | 657 | 2.583 \[2.502, 2.667\] | ahead |
| Wikidata 268 MB | 10 | gzfast marker-path | 0.598 \[0.588, 0.607\] | 3.85 | 327 | 8.988 \[8.682, 9.304\] | ahead |
| Wikidata 268 MB | 20 | upigz | 4.865 \[4.806, 4.925\] | 11.91 | 100 |  |  |
| Wikidata 268 MB | 20 | gzippy | 3.489 \[3.452, 3.525\] | 14.47 | 573 | 1.395 \[1.349, 1.442\] | ahead |
| Wikidata 268 MB | 20 | rapidgzip | 3.151 \[3.136, 3.167\] | 13.07 | 508 | 1.544 \[1.502, 1.587\] | ahead |
| Wikidata 268 MB | 20 | rapidgzip-rust | 2.500 \[2.490, 2.510\] | 6.68 | 348 | 1.946 \[1.897, 1.997\] | ahead |
| Wikidata 268 MB | 20 | riptide | 2.076 \[2.019, 2.135\] | 9.71 | 693 | 2.344 \[2.222, 2.472\] | ahead |
| Wikidata 268 MB | 20 | gzfast marker-path | 0.570 \[0.562, 0.578\] | 3.82 | 357 | 8.535 \[8.189, 8.896\] | ahead |
| Wikidata 1.34 GB | 1 | gzippy | 1.771 \[1.766, 1.775\] | 1.00 | 24 | 0.584 \[0.581, 0.586\] | behind |
| Wikidata 1.34 GB | 1 | ISA-L | 1.726 \[1.723, 1.730\] | 1.00 | 4 | 0.599 \[0.597, 0.601\] | behind |
| Wikidata 1.34 GB | 1 | rapidgzip-rust | 1.554 \[1.551, 1.557\] | 1.00 | 9 | 0.665 \[0.663, 0.667\] | behind |
| Wikidata 1.34 GB | 1 | rapidgzip | 1.484 \[1.482, 1.487\] | 1.00 | 79 | 0.697 \[0.695, 0.699\] | behind |
| Wikidata 1.34 GB | 1 | libdeflate | 1.327 \[1.324, 1.330\] | 1.00 | 1,467 | 0.779 \[0.776, 0.782\] | behind |
| Wikidata 1.34 GB | 1 | upigz | 1.034 \[1.033, 1.035\] | 1.00 | 198 |  |  |
| Wikidata 1.34 GB | 10 | upigz | 5.993 \[5.916, 6.070\] | 6.96 | 225 |  |  |
| Wikidata 1.34 GB | 10 | gzippy | 3.865 \[3.821, 3.911\] | 8.83 | 1,153 | 1.550 \[1.507, 1.594\] | ahead |
| Wikidata 1.34 GB | 10 | rapidgzip | 3.710 \[3.685, 3.735\] | 8.89 | 1,076 | 1.615 \[1.582, 1.649\] | ahead |
| Wikidata 1.34 GB | 10 | rapidgzip-rust | 3.174 \[3.170, 3.178\] | 7.98 | 433 | 1.888 \[1.852, 1.926\] | ahead |
| Wikidata 1.34 GB | 20 | upigz | 5.849 \[5.803, 5.894\] | 13.15 | 254 |  |  |
| Wikidata 1.34 GB | 20 | gzippy | 3.984 \[3.944, 4.024\] | 16.70 | 2,094 | 1.468 \[1.438, 1.499\] | ahead |
| Wikidata 1.34 GB | 20 | rapidgzip | 3.793 \[3.780, 3.807\] | 17.42 | 2,150 | 1.542 \[1.521, 1.563\] | ahead |
| Wikidata 1.34 GB | 20 | rapidgzip-rust | 3.113 \[3.108, 3.119\] | 8.45 | 673 | 1.879 \[1.854, 1.903\] | ahead |
| Silesia 212 MB | 1 | ISA-L | 1.121 \[1.113, 1.129\] | 1.00 | 4 | 0.517 \[0.510, 0.524\] | behind |
| Silesia 212 MB | 1 | gzippy | 1.101 \[1.093, 1.109\] | 1.00 | 23 | 0.526 \[0.520, 0.533\] | behind |
| Silesia 212 MB | 1 | rapidgzip | 0.979 \[0.974, 0.984\] | 1.00 | 54 | 0.592 \[0.584, 0.600\] | behind |
| Silesia 212 MB | 1 | rapidgzip-rust | 0.955 \[0.951, 0.959\] | 1.00 | 9 | 0.607 \[0.598, 0.615\] | behind |
| Silesia 212 MB | 1 | libdeflate | 0.897 \[0.890, 0.903\] | 1.00 | 268 | 0.646 \[0.635, 0.657\] | behind |
| Silesia 212 MB | 1 | rust-djinn | 0.635 \[0.633, 0.638\] | 1.00 | 270 | 0.912 \[0.901, 0.923\] | behind |
| Silesia 212 MB | 1 | riptide | 0.589 \[0.586, 0.591\] | 1.90 | 378 | 0.985 \[0.974, 0.995\] | level |
| Silesia 212 MB | 1 | upigz | 0.579 \[0.577, 0.582\] | 1.00 | 81 |  |  |
| Silesia 212 MB | 1 | gzfast marker-path | 0.492 \[0.491, 0.494\] | 1.00 | 12 | 1.177 \[1.167, 1.187\] | ahead |
| Silesia 212 MB | 1 | gzfast | 0.491 \[0.490, 0.493\] | 1.00 | 12 | 1.179 \[1.169, 1.189\] | ahead |
| Silesia 212 MB | 1 | pigz helpers | 0.469 \[0.467, 0.470\] | 1.17 | 2 | 1.237 \[1.225, 1.248\] | ahead |
| Silesia 212 MB | 1 | GNU gzip | 0.463 \[0.462, 0.465\] | 1.00 | 2 | 1.251 \[1.244, 1.258\] | ahead |
| Silesia 212 MB | 1 | pigz | 0.460 \[0.459, 0.462\] | 1.00 | 2 | 1.259 \[1.247, 1.270\] | ahead |
| Silesia 212 MB | 4 | rapidgzip | 2.109 \[2.104, 2.114\] | 3.62 | 133 | 0.803 \[0.798, 0.807\] | behind |
| Silesia 212 MB | 4 | rapidgzip-rust | 1.808 \[1.799, 1.816\] | 3.62 | 132 | 0.937 \[0.929, 0.944\] | behind |
| Silesia 212 MB | 4 | gzippy | 1.771 \[1.767, 1.776\] | 3.73 | 134 | 0.956 \[0.950, 0.962\] | unresolved |
| Silesia 212 MB | 4 | upigz | 1.693 \[1.690, 1.696\] | 3.22 | 125 |  |  |
| Silesia 212 MB | 4 | riptide | 1.087 \[1.083, 1.091\] | 3.76 | 415 | 1.557 \[1.547, 1.568\] | ahead |
| Silesia 212 MB | 4 | gzfast marker-path | 0.254 \[0.253, 0.254\] | 2.28 | 223 | 6.677 \[6.642, 6.713\] | ahead |
| Silesia 212 MB | 10 | rapidgzip | 2.995 \[2.968, 3.023\] | 6.21 | 252 | 0.868 \[0.845, 0.893\] | behind |
| Silesia 212 MB | 10 | gzippy | 2.898 \[2.870, 2.926\] | 7.70 | 263 | 0.898 \[0.879, 0.917\] | behind |
| Silesia 212 MB | 10 | upigz | 2.601 \[2.577, 2.626\] | 6.49 | 111 |  |  |
| Silesia 212 MB | 10 | rapidgzip-rust | 2.315 \[2.299, 2.331\] | 6.25 | 236 | 1.124 \[1.103, 1.144\] | ahead |
| Silesia 212 MB | 10 | riptide | 1.859 \[1.846, 1.873\] | 7.23 | 431 | 1.399 \[1.369, 1.430\] | ahead |
| Silesia 212 MB | 10 | gzfast marker-path | 0.298 \[0.294, 0.302\] | 3.02 | 347 | 8.728 \[8.464, 9.000\] | ahead |
| Silesia 212 MB | 20 | gzippy | 3.086 \[3.056, 3.115\] | 13.23 | 372 | 0.872 \[0.855, 0.888\] | behind |
| Silesia 212 MB | 20 | rapidgzip | 3.026 \[2.986, 3.066\] | 9.15 | 295 | 0.889 \[0.864, 0.914\] | behind |
| Silesia 212 MB | 20 | upigz | 2.689 \[2.676, 2.703\] | 10.77 | 134 |  |  |
| Silesia 212 MB | 20 | rapidgzip-rust | 2.414 \[2.400, 2.428\] | 6.35 | 223 | 1.114 \[1.100, 1.129\] | ahead |
| Silesia 212 MB | 20 | riptide | 2.066 \[2.049, 2.083\] | 10.98 | 470 | 1.302 \[1.282, 1.322\] | ahead |
| Silesia 212 MB | 20 | gzfast marker-path | 0.292 \[0.288, 0.295\] | 3.04 | 363 | 9.223 \[9.051, 9.398\] | ahead |

upigz against its own duplicate: Wikidata 268 MB 0.993 \[0.977, 1.010\]; Wikidata 1.34 GB 1.001 \[0.986, 1.016\]; Silesia 212 MB 0.999 \[0.989, 1.009\].

#### Fresh whole output

| File | Workers | Decoder | GB/s \[95%\] | CPUs | Peak MiB | upigz over it | Verdict on upigz |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Wikidata 268 MB | 1 | libdeflate | 1.451 \[1.432, 1.470\] | 1.00 | 296 | 0.713 \[0.691, 0.735\] | behind |
| Wikidata 268 MB | 1 | gzippy | 1.235 \[1.221, 1.248\] | 1.00 | 302 | 0.838 \[0.812, 0.864\] | behind |
| Wikidata 268 MB | 1 | ISA-L | 1.210 \[1.197, 1.222\] | 1.00 | 296 | 0.855 \[0.827, 0.884\] | behind |
| Wikidata 268 MB | 1 | zlib-rs | 1.112 \[1.101, 1.124\] | 1.00 | 296 | 0.930 \[0.897, 0.964\] | behind |
| Wikidata 268 MB | 1 | rapidgzip-rust | 1.097 \[1.091, 1.104\] | 1.00 | 302 | 0.942 \[0.922, 0.963\] | behind |
| Wikidata 268 MB | 1 | zlib-ng | 1.095 \[1.086, 1.104\] | 1.00 | 296 | 0.945 \[0.933, 0.956\] | behind |
| Wikidata 268 MB | 1 | upigz | 1.034 \[1.025, 1.044\] | 1.26 | 308 |  |  |
| Wikidata 268 MB | 1 | rapidgzip | 0.985 \[0.977, 0.993\] | 1.00 | 364 | 1.050 \[1.019, 1.082\] | ahead |
| Wikidata 268 MB | 1 | rust-djinn | 0.858 \[0.854, 0.862\] | 1.00 | 296 | 1.205 \[1.180, 1.231\] | ahead |
| Wikidata 268 MB | 1 | zune-inflate | 0.736 \[0.730, 0.742\] | 1.00 | 296 | 1.405 \[1.373, 1.438\] | ahead |
| Wikidata 268 MB | 4 | upigz | 2.791 \[2.772, 2.810\] | 3.96 | 352 |  |  |
| Wikidata 268 MB | 4 | rapidgzip-rust | 1.834 \[1.823, 1.846\] | 3.56 | 433 | 1.522 \[1.506, 1.537\] | ahead |
| Wikidata 268 MB | 4 | rapidgzip | 1.695 \[1.646, 1.745\] | 3.46 | 538 | 1.647 \[1.544, 1.756\] | ahead |
| Wikidata 268 MB | 4 | gzippy | 1.226 \[1.215, 1.239\] | 1.00 | 302 | 2.276 \[2.233, 2.319\] | ahead |
| Wikidata 268 MB | 10 | upigz | 2.921 \[2.880, 2.963\] | 4.46 | 330 |  |  |
| Wikidata 268 MB | 10 | gzippy | 1.946 \[1.894, 1.999\] | 5.81 | 778 | 1.501 \[1.443, 1.561\] | ahead |
| Wikidata 268 MB | 10 | rapidgzip-rust | 1.797 \[1.786, 1.809\] | 3.84 | 532 | 1.625 \[1.575, 1.676\] | ahead |
| Wikidata 268 MB | 10 | rapidgzip | 1.786 \[1.763, 1.808\] | 5.03 | 773 | 1.636 \[1.578, 1.696\] | ahead |
| Wikidata 268 MB | 20 | upigz | 2.696 \[2.670, 2.722\] | 5.57 | 356 |  |  |
| Wikidata 268 MB | 20 | gzippy | 1.926 \[1.906, 1.946\] | 9.30 | 822 | 1.400 \[1.360, 1.440\] | ahead |
| Wikidata 268 MB | 20 | rapidgzip | 1.871 \[1.855, 1.888\] | 8.40 | 800 | 1.441 \[1.407, 1.474\] | ahead |
| Wikidata 268 MB | 20 | rapidgzip-rust | 1.738 \[1.726, 1.750\] | 4.17 | 610 | 1.551 \[1.519, 1.583\] | ahead |
| Wikidata 1.34 GB | 1 | libdeflate | 1.488 \[1.484, 1.493\] | 1.00 | 1,467 | 0.733 \[0.730, 0.737\] | behind |
| Wikidata 1.34 GB | 1 | gzippy | 1.276 \[1.272, 1.280\] | 1.00 | 1,473 | 0.855 \[0.849, 0.861\] | behind |
| Wikidata 1.34 GB | 1 | ISA-L | 1.236 \[1.233, 1.240\] | 1.00 | 1,468 | 0.883 \[0.876, 0.889\] | behind |
| Wikidata 1.34 GB | 1 | rapidgzip-rust | 1.135 \[1.133, 1.138\] | 1.00 | 1,473 | 0.961 \[0.955, 0.967\] | level |
| Wikidata 1.34 GB | 1 | upigz | 1.091 \[1.088, 1.094\] | 1.27 | 1,478 |  |  |
| Wikidata 1.34 GB | 1 | rapidgzip | 1.048 \[1.044, 1.051\] | 1.00 | 1,544 | 1.042 \[1.033, 1.050\] | unresolved |
| Wikidata 1.34 GB | 10 | upigz | 3.111 \[3.080, 3.142\] | 4.50 | 1,505 |  |  |
| Wikidata 1.34 GB | 10 | gzippy | 2.277 \[2.231, 2.324\] | 6.40 | 3,042 | 1.366 \[1.312, 1.422\] | ahead |
| Wikidata 1.34 GB | 10 | rapidgzip | 2.275 \[2.249, 2.302\] | 7.03 | 2,944 | 1.367 \[1.336, 1.399\] | ahead |
| Wikidata 1.34 GB | 10 | rapidgzip-rust | 2.051 \[2.035, 2.067\] | 4.03 | 1,846 | 1.517 \[1.483, 1.551\] | ahead |
| Wikidata 1.34 GB | 20 | upigz | 2.902 \[2.882, 2.921\] | 5.16 | 1,534 |  |  |
| Wikidata 1.34 GB | 20 | rapidgzip | 2.100 \[2.088, 2.112\] | 10.69 | 3,821 | 1.382 \[1.361, 1.403\] | ahead |
| Wikidata 1.34 GB | 20 | gzippy | 2.096 \[2.087, 2.105\] | 10.05 | 3,881 | 1.384 \[1.370, 1.398\] | ahead |
| Wikidata 1.34 GB | 20 | rapidgzip-rust | 1.998 \[1.983, 2.013\] | 4.48 | 2,012 | 1.452 \[1.421, 1.484\] | ahead |
| Silesia 212 MB | 1 | libdeflate | 1.035 \[1.028, 1.043\] | 1.00 | 269 | 0.597 \[0.588, 0.607\] | behind |
| Silesia 212 MB | 1 | ISA-L | 0.914 \[0.907, 0.921\] | 1.00 | 269 | 0.677 \[0.669, 0.685\] | behind |
| Silesia 212 MB | 1 | gzippy | 0.902 \[0.895, 0.909\] | 1.00 | 281 | 0.686 \[0.676, 0.696\] | behind |
| Silesia 212 MB | 1 | rapidgzip | 0.794 \[0.789, 0.800\] | 1.00 | 317 | 0.779 \[0.768, 0.789\] | behind |
| Silesia 212 MB | 1 | zlib-rs | 0.793 \[0.787, 0.799\] | 1.00 | 269 | 0.780 \[0.767, 0.793\] | behind |
| Silesia 212 MB | 1 | rapidgzip-rust | 0.781 \[0.775, 0.786\] | 1.00 | 275 | 0.792 \[0.779, 0.806\] | behind |
| Silesia 212 MB | 1 | zlib-ng | 0.771 \[0.768, 0.774\] | 1.00 | 269 | 0.802 \[0.791, 0.813\] | behind |
| Silesia 212 MB | 1 | rust-djinn | 0.691 \[0.686, 0.696\] | 1.00 | 269 | 0.895 \[0.885, 0.905\] | behind |
| Silesia 212 MB | 1 | upigz | 0.618 \[0.616, 0.621\] | 1.15 | 283 |  |  |
| Silesia 212 MB | 1 | zune-inflate | 0.557 \[0.553, 0.560\] | 1.00 | 269 | 1.111 \[1.098, 1.125\] | ahead |
| Silesia 212 MB | 4 | upigz | 2.015 \[2.004, 2.026\] | 4.26 | 330 |  |  |
| Silesia 212 MB | 4 | rapidgzip | 1.857 \[1.852, 1.863\] | 3.67 | 402 | 1.085 \[1.074, 1.096\] | ahead |
| Silesia 212 MB | 4 | rapidgzip-rust | 1.573 \[1.555, 1.591\] | 3.65 | 380 | 1.281 \[1.260, 1.302\] | ahead |
| Silesia 212 MB | 4 | gzippy | 1.512 \[1.491, 1.534\] | 3.76 | 388 | 1.332 \[1.308, 1.357\] | ahead |
| Silesia 212 MB | 10 | upigz | 2.372 \[2.353, 2.392\] | 6.58 | 313 |  |  |
| Silesia 212 MB | 10 | rapidgzip | 2.364 \[2.293, 2.436\] | 5.69 | 531 | 1.004 \[0.949, 1.062\] | unresolved |
| Silesia 212 MB | 10 | gzippy | 2.063 \[2.010, 2.117\] | 6.39 | 516 | 1.150 \[1.080, 1.224\] | ahead |
| Silesia 212 MB | 10 | rapidgzip-rust | 1.674 \[1.637, 1.713\] | 4.53 | 479 | 1.417 \[1.349, 1.489\] | ahead |
| Silesia 212 MB | 20 | rapidgzip | 2.260 \[2.205, 2.317\] | 7.65 | 563 | 0.975 \[0.935, 1.017\] | unresolved |
| Silesia 212 MB | 20 | upigz | 2.205 \[2.194, 2.215\] | 8.22 | 336 |  |  |
| Silesia 212 MB | 20 | gzippy | 1.917 \[1.897, 1.937\] | 8.98 | 625 | 1.150 \[1.128, 1.173\] | ahead |
| Silesia 212 MB | 20 | rapidgzip-rust | 1.779 \[1.763, 1.795\] | 4.70 | 466 | 1.239 \[1.213, 1.266\] | ahead |

upigz against its own duplicate: Wikidata 268 MB 1.004 \[0.993, 1.015\]; Wikidata 1.34 GB 0.999 \[0.985, 1.014\]; Silesia 212 MB 1.002 \[0.987, 1.018\].

#### Bounded streaming

| File | Workers | Decoder | GB/s \[95%\] | CPUs | Peak MiB | upigz over it | Verdict on upigz |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Wikidata 268 MB | 1 | gzippy | 1.726 \[1.717, 1.736\] | 1.00 | 46 | 0.602 \[0.596, 0.609\] | behind |
| Wikidata 268 MB | 1 | ISA-L | 1.641 \[1.633, 1.648\] | 1.00 | 40 | 0.634 \[0.628, 0.639\] | behind |
| Wikidata 268 MB | 1 | rapidgzip-rust | 1.485 \[1.477, 1.493\] | 1.00 | 46 | 0.700 \[0.693, 0.708\] | behind |
| Wikidata 268 MB | 1 | zlib-rs | 1.465 \[1.459, 1.471\] | 1.00 | 40 | 0.710 \[0.703, 0.717\] | behind |
| Wikidata 268 MB | 1 | zlib-ng | 1.446 \[1.441, 1.451\] | 1.00 | 40 | 0.719 \[0.714, 0.724\] | behind |
| Wikidata 268 MB | 1 | rapidgzip | 1.331 \[1.325, 1.337\] | 1.00 | 108 | 0.781 \[0.776, 0.787\] | behind |
| Wikidata 268 MB | 1 | upigz | 1.040 \[1.037, 1.043\] | 1.00 | 50 |  |  |
| Wikidata 268 MB | 4 | upigz | 3.547 \[3.531, 3.562\] | 3.79 | 89 |  |  |
| Wikidata 268 MB | 4 | rapidgzip-rust | 2.421 \[2.410, 2.431\] | 3.89 | 198 | 1.465 \[1.450, 1.480\] | ahead |
| Wikidata 268 MB | 4 | rapidgzip | 1.932 \[1.924, 1.940\] | 3.49 | 307 | 1.835 \[1.817, 1.854\] | ahead |
| Wikidata 268 MB | 4 | gzippy | 1.739 \[1.730, 1.748\] | 1.00 | 46 | 2.039 \[2.023, 2.055\] | ahead |
| Wikidata 268 MB | 10 | upigz | 7.593 \[7.473, 7.716\] | 8.92 | 74 |  |  |
| Wikidata 268 MB | 10 | gzippy | 3.401 \[3.355, 3.448\] | 8.21 | 438 | 2.233 \[2.139, 2.330\] | ahead |
| Wikidata 268 MB | 10 | rapidgzip | 2.827 \[2.768, 2.888\] | 6.91 | 526 | 2.686 \[2.581, 2.794\] | ahead |
| Wikidata 268 MB | 10 | rapidgzip-rust | 2.716 \[2.706, 2.725\] | 6.20 | 313 | 2.796 \[2.724, 2.871\] | ahead |
| Wikidata 268 MB | 20 | upigz | 6.827 \[6.754, 6.901\] | 16.12 | 101 |  |  |
| Wikidata 268 MB | 20 | gzippy | 3.805 \[3.780, 3.830\] | 15.62 | 574 | 1.794 \[1.750, 1.840\] | ahead |
| Wikidata 268 MB | 20 | rapidgzip | 3.414 \[3.403, 3.425\] | 14.32 | 546 | 2.000 \[1.962, 2.039\] | ahead |
| Wikidata 268 MB | 20 | rapidgzip-rust | 2.637 \[2.627, 2.648\] | 6.92 | 395 | 2.589 \[2.536, 2.642\] | ahead |
| Wikidata 1.34 GB | 1 | gzippy | 1.831 \[1.829, 1.833\] | 1.00 | 194 | 0.598 \[0.597, 0.599\] | behind |
| Wikidata 1.34 GB | 1 | ISA-L | 1.706 \[1.704, 1.707\] | 1.00 | 188 | 0.642 \[0.640, 0.643\] | behind |
| Wikidata 1.34 GB | 1 | rapidgzip-rust | 1.561 \[1.557, 1.565\] | 1.00 | 193 | 0.701 \[0.699, 0.704\] | behind |
| Wikidata 1.34 GB | 1 | rapidgzip | 1.464 \[1.462, 1.466\] | 1.00 | 264 | 0.748 \[0.746, 0.749\] | behind |
| Wikidata 1.34 GB | 1 | upigz | 1.095 \[1.093, 1.096\] | 1.00 | 198 |  |  |
| Wikidata 1.34 GB | 10 | upigz | 8.705 \[8.563, 8.849\] | 9.62 | 225 |  |  |
| Wikidata 1.34 GB | 10 | gzippy | 3.971 \[3.940, 4.002\] | 8.96 | 1,294 | 2.192 \[2.137, 2.248\] | ahead |
| Wikidata 1.34 GB | 10 | rapidgzip | 3.805 \[3.789, 3.820\] | 9.02 | 1,229 | 2.288 \[2.238, 2.339\] | ahead |
| Wikidata 1.34 GB | 10 | rapidgzip-rust | 3.255 \[3.251, 3.259\] | 8.05 | 614 | 2.674 \[2.608, 2.742\] | ahead |
| Wikidata 1.34 GB | 20 | upigz | 8.442 \[8.386, 8.499\] | 18.18 | 254 |  |  |
| Wikidata 1.34 GB | 20 | gzippy | 4.084 \[4.046, 4.122\] | 17.12 | 2,199 | 2.067 \[2.036, 2.099\] | ahead |
| Wikidata 1.34 GB | 20 | rapidgzip | 3.931 \[3.921, 3.941\] | 17.88 | 2,364 | 2.148 \[2.123, 2.173\] | ahead |
| Wikidata 1.34 GB | 20 | rapidgzip-rust | 3.221 \[3.215, 3.227\] | 8.73 | 900 | 2.621 \[2.594, 2.648\] | ahead |
| Silesia 212 MB | 1 | ISA-L | 1.144 \[1.139, 1.149\] | 1.00 | 67 | 0.539 \[0.534, 0.543\] | behind |
| Silesia 212 MB | 1 | gzippy | 1.138 \[1.134, 1.142\] | 1.00 | 79 | 0.542 \[0.538, 0.546\] | behind |
| Silesia 212 MB | 1 | rapidgzip | 0.995 \[0.991, 1.000\] | 1.00 | 119 | 0.620 \[0.614, 0.625\] | behind |
| Silesia 212 MB | 1 | rapidgzip-rust | 0.957 \[0.952, 0.961\] | 1.00 | 72 | 0.645 \[0.639, 0.650\] | behind |
| Silesia 212 MB | 1 | zlib-rs | 0.949 \[0.946, 0.952\] | 1.00 | 67 | 0.650 \[0.644, 0.655\] | behind |
| Silesia 212 MB | 1 | zlib-ng | 0.919 \[0.915, 0.922\] | 1.00 | 67 | 0.671 \[0.667, 0.676\] | behind |
| Silesia 212 MB | 1 | upigz | 0.617 \[0.615, 0.618\] | 1.00 | 81 |  |  |
| Silesia 212 MB | 4 | rapidgzip | 2.220 \[2.217, 2.223\] | 3.73 | 201 | 0.942 \[0.939, 0.945\] | behind |
| Silesia 212 MB | 4 | upigz | 2.091 \[2.088, 2.095\] | 3.76 | 124 |  |  |
| Silesia 212 MB | 4 | gzippy | 1.870 \[1.866, 1.874\] | 3.87 | 182 | 1.118 \[1.114, 1.123\] | ahead |
| Silesia 212 MB | 4 | rapidgzip-rust | 1.868 \[1.860, 1.876\] | 3.69 | 194 | 1.120 \[1.112, 1.127\] | ahead |
| Silesia 212 MB | 10 | upigz | 3.673 \[3.636, 3.710\] | 8.78 | 111 |  |  |
| Silesia 212 MB | 10 | rapidgzip | 3.298 \[3.280, 3.316\] | 6.57 | 313 | 1.114 \[1.093, 1.135\] | ahead |
| Silesia 212 MB | 10 | gzippy | 3.168 \[3.139, 3.197\] | 8.20 | 292 | 1.159 \[1.131, 1.189\] | ahead |
| Silesia 212 MB | 10 | rapidgzip-rust | 2.526 \[2.504, 2.548\] | 6.73 | 302 | 1.454 \[1.422, 1.487\] | ahead |
| Silesia 212 MB | 20 | upigz | 3.858 \[3.832, 3.884\] | 14.93 | 135 |  |  |
| Silesia 212 MB | 20 | rapidgzip | 3.513 \[3.467, 3.559\] | 10.37 | 361 | 1.098 \[1.080, 1.117\] | ahead |
| Silesia 212 MB | 20 | gzippy | 3.391 \[3.368, 3.414\] | 14.46 | 402 | 1.138 \[1.124, 1.152\] | ahead |
| Silesia 212 MB | 20 | rapidgzip-rust | 2.603 \[2.588, 2.617\] | 6.76 | 296 | 1.482 \[1.468, 1.497\] | ahead |

upigz against its own duplicate: Wikidata 268 MB 1.012 \[0.989, 1.035\]; Wikidata 1.34 GB 1.007 \[0.986, 1.029\]; Silesia 212 MB 1.002 \[0.989, 1.015\].

#### rapidgzip without --verify: not ranked

Its default skips the CRC-32, and it returned success with wrong bytes on damaged files, so it isn't a compatible competitor. It was timed in the same rounds as the CLI rows.

| File | Workers | Decoder | GB/s \[95%\] | CPUs | Peak MiB | upigz over it | Verdict on upigz |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Wikidata 268 MB | 1 | rapidgzip | 1.385 \[1.378, 1.393\] | 1.00 | 70 | 0.711 \[0.705, 0.716\] | behind |
| Wikidata 268 MB | 4 | rapidgzip | 1.913 \[1.905, 1.922\] | 3.45 | 270 | 1.527 \[1.515, 1.538\] | ahead |
| Wikidata 268 MB | 10 | rapidgzip | 2.820 \[2.754, 2.887\] | 6.63 | 487 | 1.905 \[1.849, 1.963\] | ahead |
| Wikidata 268 MB | 20 | rapidgzip | 3.406 \[3.383, 3.430\] | 13.44 | 507 | 1.428 \[1.410, 1.447\] | ahead |
| Silesia 212 MB | 1 | rapidgzip | 1.000 \[0.994, 1.007\] | 1.00 | 54 | 0.579 \[0.572, 0.586\] | behind |
| Silesia 212 MB | 4 | rapidgzip | 2.150 \[2.145, 2.155\] | 3.60 | 140 | 0.788 \[0.784, 0.791\] | behind |
| Silesia 212 MB | 10 | rapidgzip | 3.081 \[3.052, 3.109\] | 6.22 | 249 | 0.844 \[0.830, 0.859\] | behind |
| Silesia 212 MB | 20 | rapidgzip | 3.121 \[3.089, 3.153\] | 9.20 | 295 | 0.862 \[0.849, 0.875\] | behind |
| Wikidata 1.34 GB | 1 | rapidgzip | 1.549 \[1.546, 1.552\] | 1.00 | 79 | 0.668 \[0.666, 0.669\] | behind |
| Wikidata 1.34 GB | 10 | rapidgzip | 4.039 \[3.986, 4.093\] | 8.92 | 1,011 | 1.484 \[1.445, 1.523\] | ahead |
| Wikidata 1.34 GB | 20 | rapidgzip | 4.192 \[4.174, 4.210\] | 17.30 | 2,115 | 1.395 \[1.381, 1.410\] | ahead |

## What was compared

| Contract | The clock covers |
| --- | --- |
| **CLI end-to-end** | The command, from launch to exit: a cached file in, `/dev/null` out. |
| **Fresh whole output** | The library call that returns the whole output, its allocation included. The input is in memory. |
| **Bounded streaming** | The library call that writes in order to `/dev/null`, holding only part of the output. |

A decoder is missing from a contract when it has no such command or call. All three files are `gzip -6`. The 1.34 GB file was timed only with five of the rivals, and not with 4 workers.

- **Requested workers aren't CPUs used.** gzippy decoded the 268 MB Wikidata file on one CPU when given 4 workers. riptide used about two for 1 worker, and upigz 0.1.0 used 1.15 to 1.27 in the whole-output contract. The full table has each figure.
- **Every program was built for x86-64-v3** from unmodified source. That helps upigz more than the decoders that choose their fastest code at run time. upigz's PyPI wheels aren't built that way.
- **The control:** upigz also ran twice in every round. In all nine file and contract pairs, its two copies agreed to within 5%.
- **The method** was [registered](<https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-30-compete-0.1.0/registration.md>) and reviewed before the run. The [inventory](<https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-30-compete-0.1.0/inventory.md>) says what was left out, and what each decoder does with a damaged file.

| Decoder | Version | On one ordinary member |
| --- | --- | --- |
| upigz | 0.1.0 | parallel |
| GNU gzip | 1.15 | serial |
| gzfast | 0.4.0 | serial |
| gzfast marker-path | 0.4.0 | parallel, with its experimental `--marker-path` |
| gzippy | 1.1.2 | parallel |
| ISA-L | 2.32.1 | serial |
| libdeflate | 1.27 | serial |
| pigz | 2.8 | serial, no helper threads |
| pigz helpers | 2.8 | serial inflate; its default helper threads read, write and check |
| rapidgzip | 0.17.0 | parallel |
| rapidgzip-rust | 0.3.2 | parallel |
| riptide | `e2e38d5` | parallel |
| rust-djinn | `5cf5830` | serial |
| zlib-ng | 2.3.3 | serial |
| zlib-rs | 0.6.10 | serial |
| zune-inflate | 0.2.56 | serial |

## On a cloud VM: a separate, noisier run

upigz 0.1.0 again, on a shared virtual machine with 4 virtual CPUs (30 December 2026). These numbers don't mix with the i9's. The control failed in eight of nine pairs, so **the order is provisional** except in the outlined row, marked ✓. Here "highest" means only the higher throughput.

Test [**1 worker****0/9 highest**31/82 matched wins](<#vm-1>) [**2 workers****6/9 highest**28/33 matched wins](<#vm-2>) [**4 workers****7/9 highest**30/33 matched wins](<#vm-4>)

CLI end-to-end

Wikidata 268 MB [**−38%****\#6 / 14***vs* gzippy](<#vm-1-cli-wd-256>) [**−2%****\#2 / 6***vs* gzippy](<#vm-2-cli-wd-256>) [**\+57%****\#1 / 6***vs* rapidgzip-rust](<#vm-4-cli-wd-256>)

Wikidata 1.34 GB [**−40%****\#6 / 13***vs* gzippy](<#vm-1-cli-wd-race>) [**\+4%****\#1 / 6***vs* rapidgzip](<#vm-2-cli-wd-race>) [**\+53%****\#1 / 6***vs* rapidgzip-rust](<#vm-4-cli-wd-race>)

Silesia 212 MB [**−43%****\#7 / 14***vs* gzippy](<#vm-1-cli-silesia>) [**−25%****\#3 / 6***vs* rapidgzip](<#vm-2-cli-silesia>) [**−14%****\#3 / 6***vs* rapidgzip](<#vm-4-cli-silesia>)

Fresh whole output

Wikidata 268 MB ✓ [**−31%****\#5 / 10***vs* libdeflate](<#vm-1-fresh-wd-256>) [**\+20%****\#1 / 4***vs* rapidgzip](<#vm-2-fresh-wd-256>) [**\+63%****\#1 / 4***vs* rapidgzip-rust](<#vm-4-fresh-wd-256>)

Wikidata 1.34 GB [**−26%****\#6 / 9***vs* libdeflate](<#vm-1-fresh-wd-race>) [**\+24%****\#1 / 4***vs* rapidgzip](<#vm-2-fresh-wd-race>) [**\+68%****\#1 / 4***vs* rapidgzip-rust](<#vm-4-fresh-wd-race>)

Silesia 212 MB [**−38%****\#9 / 10***vs* libdeflate](<#vm-1-fresh-silesia>) [**\+0.8%****\#1 / 4***vs* rapidgzip](<#vm-2-fresh-silesia>) [**\+12%****\#1 / 4***vs* rapidgzip](<#vm-4-fresh-silesia>)

Bounded streaming

Wikidata 268 MB [**−37%****\#7 / 7***vs* gzippy](<#vm-1-stream-wd-256>) [**\+4%****\#1 / 4***vs* gzippy](<#vm-2-stream-wd-256>) [**\+68%****\#1 / 4***vs* rapidgzip-rust](<#vm-4-stream-wd-256>)

Wikidata 1.34 GB [**−36%****\#7 / 7***vs* ISA-L](<#vm-1-stream-wd-race>) [**\+2%****\#1 / 4***vs* rapidgzip](<#vm-2-stream-wd-race>) [**\+69%****\#1 / 4***vs* rapidgzip-rust](<#vm-4-stream-wd-race>)

Silesia 212 MB [**−44%****\#7 / 7***vs* ISA-L](<#vm-1-stream-silesia>) [**−17%****\#3 / 4***vs* rapidgzip](<#vm-2-stream-silesia>) [**−1%****\#2 / 4***vs* rapidgzip](<#vm-4-stream-silesia>)

**The VM's ranked bars and full table**

lean-zip was measured only here.

### 1 requested worker upigz is highest in 0 of 9

#### CLI end-to-end  
Wikidata 268 MB

1. gzippy1.26
2. ISA-L1.19
3. libdeflate1.04
4. rapidgzip1.01
5. rapidgzip-rust0.99
6. upigz0.78**−38%**
7. rust-djinn0.59
8. GNU gzip0.57
9. gzfast0.56
10. pigz0.53
11. gzfast marker-path0.52
12. riptide0.44
13. pigz helpers0.42
14. lean-zip0.09

#### CLI end-to-end  
Wikidata 1.34 GB

1. gzippy1.35
2. ISA-L1.22
3. libdeflate1.10
4. rapidgzip1.06
5. rapidgzip-rust1.05
6. upigz0.82**−40%**
7. GNU gzip0.66
8. gzfast marker-path0.60
9. gzfast0.59
10. pigz0.57
11. riptide0.46
12. pigz helpers0.43
13. lean-zip0.09

#### CLI end-to-end  
Silesia 212 MB

1. gzippy0.85
2. ISA-L0.76
3. rapidgzip0.72
4. libdeflate0.70
5. rapidgzip-rust0.64
6. rust-djinn0.49
7. upigz0.48**−43%**
8. riptide0.43
9. gzfast marker-path0.34
10. gzfast0.34
11. GNU gzip0.33
12. pigz0.30
13. pigz helpers0.26
14. lean-zip0.08

#### Fresh whole output  
Wikidata 268 MB ✓

1. libdeflate1.16
2. gzippy0.96
3. ISA-L0.91
4. rapidgzip-rust0.81
5. upigz0.80**−31%**
6. zlib-rs0.80
7. rapidgzip0.79
8. zlib-ng0.78
9. rust-djinn0.61
10. zune-inflate0.52

#### Fresh whole output  
Wikidata 1.34 GB

1. libdeflate1.11
2. gzippy1.04
3. ISA-L1.00
4. zlib-rs0.86
5. rapidgzip-rust0.85
6. upigz0.82**−26%**
7. zlib-ng0.81
8. rapidgzip0.77
9. zune-inflate0.55

#### Fresh whole output  
Silesia 212 MB

1. libdeflate0.81
2. ISA-L0.70
3. gzippy0.67
4. rapidgzip0.59
5. zlib-rs0.56
6. rapidgzip-rust0.56
7. zlib-ng0.52
8. rust-djinn0.52
9. upigz0.50**−38%**
10. zune-inflate0.40

#### Bounded streaming  
Wikidata 268 MB

1. gzippy1.29
2. ISA-L1.28
3. rapidgzip-rust1.00
4. rapidgzip0.99
5. zlib-rs0.98
6. zlib-ng0.95
7. upigz0.81**−37%**

#### Bounded streaming  
Wikidata 1.34 GB

1. ISA-L1.36
2. gzippy1.33
3. zlib-rs1.09
4. rapidgzip1.08
5. zlib-ng1.05
6. rapidgzip-rust1.04
7. upigz0.87**−36%**

#### Bounded streaming  
Silesia 212 MB

1. ISA-L0.88
2. gzippy0.85
3. rapidgzip0.71
4. zlib-rs0.65
5. rapidgzip-rust0.64
6. zlib-ng0.60
7. upigz0.50**−44%**

### 2 requested workers upigz is highest in 6 of 9

#### CLI end-to-end  
Wikidata 268 MB

1. gzippy1.25
2. upigz1.23**−2%**
3. rapidgzip1.19
4. rapidgzip-rust0.91
5. riptide0.59
6. gzfast marker-path0.22

#### CLI end-to-end  
Wikidata 1.34 GB

1. upigz1.51**\+4%**
2. rapidgzip1.45
3. gzippy1.43
4. rapidgzip-rust1.03
5. riptide0.64
6. gzfast marker-path0.24

#### CLI end-to-end  
Silesia 212 MB

1. rapidgzip1.03
2. gzippy0.83
3. upigz0.77**−25%**
4. rapidgzip-rust0.73
5. riptide0.58
6. gzfast marker-path0.14

#### Fresh whole output  
Wikidata 268 MB ✓

1. upigz1.31**\+20%**
2. rapidgzip1.09
3. gzippy0.92
4. rapidgzip-rust0.90

#### Fresh whole output  
Wikidata 1.34 GB

1. upigz1.53**\+24%**
2. rapidgzip1.24
3. gzippy1.06
4. rapidgzip-rust1.04

#### Fresh whole output  
Silesia 212 MB

1. upigz0.90**\+0.8%**
2. rapidgzip0.89
3. rapidgzip-rust0.71
4. gzippy0.67

#### Bounded streaming  
Wikidata 268 MB

1. upigz1.37**\+4%**
2. gzippy1.33
3. rapidgzip1.23
4. rapidgzip-rust0.91

#### Bounded streaming  
Wikidata 1.34 GB

1. upigz1.47**\+2%**
2. rapidgzip1.44
3. gzippy1.39
4. rapidgzip-rust1.07

#### Bounded streaming  
Silesia 212 MB

1. rapidgzip1.03
2. gzippy0.87
3. upigz0.85**−17%**
4. rapidgzip-rust0.75

### 4 requested workers upigz is highest in 7 of 9

#### CLI end-to-end  
Wikidata 268 MB

1. upigz2.13**\+57%**
2. rapidgzip-rust1.35
3. rapidgzip1.31
4. gzippy1.31
5. riptide0.77
6. gzfast marker-path0.32

#### CLI end-to-end  
Wikidata 1.34 GB

1. upigz2.60**\+53%**
2. rapidgzip-rust1.70
3. rapidgzip1.55
4. gzippy1.38
5. riptide0.86
6. gzfast marker-path0.37

#### CLI end-to-end  
Silesia 212 MB

1. rapidgzip1.48
2. gzippy1.29
3. upigz1.27**−14%**
4. rapidgzip-rust1.13
5. riptide0.74
6. gzfast marker-path0.19

#### Fresh whole output  
Wikidata 268 MB ✓

1. upigz1.88**\+63%**
2. rapidgzip-rust1.15
3. rapidgzip1.13
4. gzippy0.96

#### Fresh whole output  
Wikidata 1.34 GB

1. upigz2.33**\+68%**
2. rapidgzip-rust1.39
3. rapidgzip1.37
4. gzippy1.03

#### Fresh whole output  
Silesia 212 MB

1. upigz1.38**\+12%**
2. rapidgzip1.23
3. gzippy1.02
4. rapidgzip-rust0.98

#### Bounded streaming  
Wikidata 268 MB

1. upigz2.39**\+68%**
2. rapidgzip-rust1.42
3. rapidgzip1.33
4. gzippy1.33

#### Bounded streaming  
Wikidata 1.34 GB

1. upigz2.96**\+69%**
2. rapidgzip-rust1.75
3. rapidgzip1.61
4. gzippy1.37

#### Bounded streaming  
Silesia 212 MB

1. rapidgzip1.57
2. upigz1.55**−1%**
3. gzippy1.33
4. rapidgzip-rust1.12

**Every figure, interval and verdict**

#### CLI end-to-end

| File | Workers | Decoder | GB/s \[95%\] | CPUs | Peak MiB | upigz over it | Verdict on upigz |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Wikidata 268 MB | 1 | gzippy | 1.264 \[1.175, 1.359\] | 1.00 | 24 | 0.616 \[0.517, 0.732\] | withheld |
| Wikidata 268 MB | 1 | ISA-L | 1.186 \[1.097, 1.282\] | 1.00 | 4 | 0.656 \[0.547, 0.786\] | withheld |
| Wikidata 268 MB | 1 | libdeflate | 1.043 \[1.002, 1.084\] | 0.99 | 296 | 0.746 \[0.646, 0.862\] | withheld |
| Wikidata 268 MB | 1 | rapidgzip | 1.010 \[0.961, 1.062\] | 1.00 | 71 | 0.770 \[0.710, 0.836\] | withheld |
| Wikidata 268 MB | 1 | rapidgzip-rust | 0.986 \[0.940, 1.033\] | 0.99 | 9 | 0.789 \[0.673, 0.926\] | withheld |
| Wikidata 268 MB | 1 | upigz | 0.778 \[0.742, 0.816\] | 1.00 | 51 |  |  |
| Wikidata 268 MB | 1 | rust-djinn | 0.594 \[0.558, 0.632\] | 0.99 | 297 | 1.310 \[1.130, 1.518\] | withheld |
| Wikidata 268 MB | 1 | GNU gzip | 0.572 \[0.537, 0.609\] | 0.99 | 2 | 1.360 \[1.154, 1.603\] | withheld |
| Wikidata 268 MB | 1 | gzfast | 0.559 \[0.526, 0.594\] | 1.00 | 12 | 1.392 \[1.281, 1.513\] | withheld |
| Wikidata 268 MB | 1 | pigz | 0.526 \[0.491, 0.564\] | 0.99 | 2 | 1.478 \[1.254, 1.743\] | withheld |
| Wikidata 268 MB | 1 | gzfast marker-path | 0.521 \[0.482, 0.563\] | 1.00 | 12 | 1.494 \[1.266, 1.763\] | withheld |
| Wikidata 268 MB | 1 | riptide | 0.440 \[0.427, 0.453\] | 1.94 | 589 | 1.768 \[1.572, 1.989\] | withheld |
| Wikidata 268 MB | 1 | pigz helpers | 0.418 \[0.407, 0.430\] | 1.25 | 2 | 1.861 \[1.684, 2.057\] | withheld |
| Wikidata 268 MB | 1 | lean-zip | 0.086 \[0.083, 0.091\] | 1.00 | 2,378 | 9.001 \[8.032, 10.088\] | withheld |
| Wikidata 268 MB | 2 | gzippy | 1.254 \[1.139, 1.381\] | 1.00 | 24 | 0.980 \[0.870, 1.103\] | withheld |
| Wikidata 268 MB | 2 | upigz | 1.228 \[1.148, 1.315\] | 1.91 | 71 |  |  |
| Wikidata 268 MB | 2 | rapidgzip | 1.194 \[1.108, 1.287\] | 1.93 | 148 | 1.029 \[0.916, 1.155\] | withheld |
| Wikidata 268 MB | 2 | rapidgzip-rust | 0.906 \[0.862, 0.953\] | 2.07 | 92 | 1.355 \[1.196, 1.536\] | withheld |
| Wikidata 268 MB | 2 | riptide | 0.586 \[0.559, 0.615\] | 2.62 | 607 | 2.095 \[1.910, 2.297\] | withheld |
| Wikidata 268 MB | 2 | gzfast marker-path | 0.221 \[0.213, 0.229\] | 1.72 | 108 | 5.558 \[4.894, 6.311\] | withheld |
| Wikidata 268 MB | 4 | upigz | 2.131 \[2.017, 2.253\] | 3.47 | 96 |  |  |
| Wikidata 268 MB | 4 | rapidgzip-rust | 1.354 \[1.301, 1.410\] | 3.51 | 165 | 1.574 \[1.389, 1.783\] | withheld |
| Wikidata 268 MB | 4 | rapidgzip | 1.312 \[1.228, 1.401\] | 3.42 | 301 | 1.625 \[1.337, 1.975\] | withheld |
| Wikidata 268 MB | 4 | gzippy | 1.307 \[1.230, 1.389\] | 1.00 | 24 | 1.631 \[1.324, 2.010\] | withheld |
| Wikidata 268 MB | 4 | riptide | 0.775 \[0.733, 0.819\] | 3.46 | 651 | 2.751 \[2.305, 3.283\] | withheld |
| Wikidata 268 MB | 4 | gzfast marker-path | 0.322 \[0.306, 0.339\] | 2.68 | 214 | 6.612 \[5.741, 7.615\] | withheld |
| Wikidata 1.34 GB | 1 | gzippy | 1.352 \[1.211, 1.508\] | 1.00 | 24 | 0.604 \[0.512, 0.713\] | withheld |
| Wikidata 1.34 GB | 1 | ISA-L | 1.220 \[1.116, 1.333\] | 1.00 | 4 | 0.670 \[0.586, 0.765\] | withheld |
| Wikidata 1.34 GB | 1 | libdeflate | 1.096 \[1.032, 1.163\] | 1.00 | 1,467 | 0.746 \[0.664, 0.838\] | withheld |
| Wikidata 1.34 GB | 1 | rapidgzip | 1.064 \[0.974, 1.162\] | 1.00 | 79 | 0.768 \[0.538, 1.096\] | withheld |
| Wikidata 1.34 GB | 1 | rapidgzip-rust | 1.053 \[0.954, 1.162\] | 1.00 | 9 | 0.776 \[0.615, 0.980\] | withheld |
| Wikidata 1.34 GB | 1 | upigz | 0.817 \[0.771, 0.866\] | 1.00 | 199 |  |  |
| Wikidata 1.34 GB | 1 | GNU gzip | 0.659 \[0.646, 0.672\] | 1.00 | 2 | 1.240 \[1.061, 1.449\] | withheld |
| Wikidata 1.34 GB | 1 | gzfast marker-path | 0.602 \[0.584, 0.620\] | 1.00 | 12 | 1.358 \[1.230, 1.500\] | withheld |
| Wikidata 1.34 GB | 1 | gzfast | 0.589 \[0.541, 0.641\] | 1.00 | 12 | 1.387 \[1.259, 1.529\] | withheld |
| Wikidata 1.34 GB | 1 | pigz | 0.573 \[0.527, 0.623\] | 1.00 | 2 | 1.426 \[1.061, 1.917\] | withheld |
| Wikidata 1.34 GB | 1 | riptide | 0.463 \[0.414, 0.518\] | 1.95 | 2,784 | 1.764 \[1.330, 2.339\] | withheld |
| Wikidata 1.34 GB | 1 | pigz helpers | 0.434 \[0.409, 0.461\] | 1.26 | 2 | 1.882 \[1.735, 2.042\] | withheld |
| Wikidata 1.34 GB | 1 | lean-zip | 0.091 \[0.086, 0.096\] | 1.00 | 11,728 | 9.023 \[8.374, 9.722\] | withheld |
| Wikidata 1.34 GB | 2 | upigz | 1.511 \[1.321, 1.728\] | 1.93 | 226 |  |  |
| Wikidata 1.34 GB | 2 | rapidgzip | 1.449 \[1.366, 1.536\] | 1.98 | 180 | 1.043 \[0.808, 1.347\] | withheld |
| Wikidata 1.34 GB | 2 | gzippy | 1.430 \[1.403, 1.457\] | 1.00 | 24 | 1.057 \[0.696, 1.603\] | withheld |
| Wikidata 1.34 GB | 2 | rapidgzip-rust | 1.029 \[0.914, 1.158\] | 2.12 | 96 | 1.468 \[1.002, 2.151\] | withheld |
| Wikidata 1.34 GB | 2 | riptide | 0.640 \[0.575, 0.712\] | 2.76 | 2,820 | 2.362 \[1.911, 2.919\] | withheld |
| Wikidata 1.34 GB | 2 | gzfast marker-path | 0.241 \[0.226, 0.257\] | 1.67 | 150 | 6.270 \[5.071, 7.754\] | withheld |
| Wikidata 1.34 GB | 4 | upigz | 2.602 \[2.137, 3.168\] | 3.58 | 247 |  |  |
| Wikidata 1.34 GB | 4 | rapidgzip-rust | 1.700 \[1.629, 1.775\] | 3.82 | 177 | 1.530 \[0.938, 2.497\] | withheld |
| Wikidata 1.34 GB | 4 | rapidgzip | 1.554 \[1.343, 1.797\] | 3.81 | 367 | 1.675 \[1.289, 2.175\] | withheld |
| Wikidata 1.34 GB | 4 | gzippy | 1.379 \[1.281, 1.484\] | 1.00 | 24 | 1.887 \[1.088, 3.274\] | withheld |
| Wikidata 1.34 GB | 4 | riptide | 0.858 \[0.766, 0.960\] | 3.77 | 2,858 | 3.034 \[2.143, 4.296\] | withheld |
| Wikidata 1.34 GB | 4 | gzfast marker-path | 0.374 \[0.335, 0.419\] | 2.75 | 259 | 6.952 \[5.175, 9.339\] | withheld |
| Silesia 212 MB | 1 | gzippy | 0.854 \[0.816, 0.893\] | 1.00 | 23 | 0.567 \[0.504, 0.639\] | withheld |
| Silesia 212 MB | 1 | ISA-L | 0.758 \[0.693, 0.830\] | 1.00 | 4 | 0.639 \[0.561, 0.727\] | withheld |
| Silesia 212 MB | 1 | rapidgzip | 0.721 \[0.696, 0.747\] | 1.00 | 55 | 0.672 \[0.622, 0.725\] | withheld |
| Silesia 212 MB | 1 | libdeflate | 0.698 \[0.608, 0.802\] | 1.00 | 268 | 0.694 \[0.531, 0.906\] | withheld |
| Silesia 212 MB | 1 | rapidgzip-rust | 0.641 \[0.624, 0.659\] | 1.00 | 9 | 0.756 \[0.719, 0.794\] | withheld |
| Silesia 212 MB | 1 | rust-djinn | 0.487 \[0.472, 0.503\] | 1.00 | 270 | 0.994 \[0.938, 1.053\] | withheld |
| Silesia 212 MB | 1 | upigz | 0.484 \[0.468, 0.501\] | 1.00 | 82 |  |  |
| Silesia 212 MB | 1 | riptide | 0.431 \[0.404, 0.460\] | 1.92 | 395 | 1.125 \[1.002, 1.262\] | withheld |
| Silesia 212 MB | 1 | gzfast marker-path | 0.338 \[0.323, 0.354\] | 1.00 | 12 | 1.434 \[1.368, 1.504\] | withheld |
| Silesia 212 MB | 1 | gzfast | 0.336 \[0.325, 0.347\] | 1.00 | 12 | 1.441 \[1.398, 1.486\] | withheld |
| Silesia 212 MB | 1 | GNU gzip | 0.330 \[0.305, 0.356\] | 1.00 | 2 | 1.469 \[1.279, 1.688\] | withheld |
| Silesia 212 MB | 1 | pigz | 0.305 \[0.284, 0.327\] | 1.00 | 2 | 1.589 \[1.443, 1.751\] | withheld |
| Silesia 212 MB | 1 | pigz helpers | 0.262 \[0.253, 0.270\] | 1.17 | 2 | 1.852 \[1.719, 1.996\] | withheld |
| Silesia 212 MB | 1 | lean-zip | 0.080 \[0.075, 0.086\] | 1.00 | 1,943 | 6.019 \[5.451, 6.646\] | withheld |
| Silesia 212 MB | 2 | rapidgzip | 1.027 \[0.957, 1.101\] | 1.95 | 89 | 0.755 \[0.592, 0.963\] | withheld |
| Silesia 212 MB | 2 | gzippy | 0.832 \[0.783, 0.883\] | 1.00 | 23 | 0.932 \[0.743, 1.168\] | withheld |
| Silesia 212 MB | 2 | upigz | 0.775 \[0.690, 0.869\] | 1.89 | 100 |  |  |
| Silesia 212 MB | 2 | rapidgzip-rust | 0.734 \[0.689, 0.782\] | 2.00 | 89 | 1.055 \[0.868, 1.283\] | withheld |
| Silesia 212 MB | 2 | riptide | 0.583 \[0.564, 0.602\] | 2.68 | 398 | 1.329 \[1.038, 1.703\] | withheld |
| Silesia 212 MB | 2 | gzfast marker-path | 0.141 \[0.134, 0.148\] | 1.64 | 179 | 5.500 \[4.535, 6.670\] | withheld |
| Silesia 212 MB | 4 | rapidgzip | 1.480 \[1.405, 1.560\] | 3.61 | 145 | 0.858 \[0.767, 0.961\] | withheld |
| Silesia 212 MB | 4 | gzippy | 1.288 \[1.174, 1.413\] | 3.68 | 154 | 0.986 \[0.900, 1.081\] | withheld |
| Silesia 212 MB | 4 | upigz | 1.270 \[1.151, 1.402\] | 3.35 | 124 |  |  |
| Silesia 212 MB | 4 | rapidgzip-rust | 1.133 \[1.066, 1.203\] | 3.37 | 129 | 1.122 \[0.981, 1.282\] | withheld |
| Silesia 212 MB | 4 | riptide | 0.736 \[0.711, 0.761\] | 3.53 | 422 | 1.727 \[1.462, 2.040\] | withheld |
| Silesia 212 MB | 4 | gzfast marker-path | 0.191 \[0.180, 0.202\] | 2.41 | 239 | 6.649 \[5.718, 7.732\] | withheld |

upigz against its own duplicate: Wikidata 268 MB 0.962 \[0.890, 1.040\]; Wikidata 1.34 GB 0.990 \[0.849, 1.153\]; Silesia 212 MB 1.036 \[0.968, 1.108\].

#### Fresh whole output

| File | Workers | Decoder | GB/s \[95%\] | CPUs | Peak MiB | upigz over it | Verdict on upigz |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Wikidata 268 MB | 1 | libdeflate | 1.160 \[1.101, 1.222\] | 1.00 | 296 | 0.694 \[0.636, 0.757\] | behind |
| Wikidata 268 MB | 1 | gzippy | 0.956 \[0.875, 1.044\] | 1.00 | 302 | 0.842 \[0.711, 0.996\] | behind |
| Wikidata 268 MB | 1 | ISA-L | 0.913 \[0.851, 0.979\] | 1.00 | 296 | 0.881 \[0.760, 1.022\] | unresolved |
| Wikidata 268 MB | 1 | rapidgzip-rust | 0.806 \[0.756, 0.860\] | 1.00 | 302 | 0.998 \[0.885, 1.126\] | unresolved |
| Wikidata 268 MB | 1 | upigz | 0.805 \[0.783, 0.827\] | 1.21 | 321 |  |  |
| Wikidata 268 MB | 1 | zlib-rs | 0.795 \[0.751, 0.842\] | 1.00 | 296 | 1.012 \[0.899, 1.140\] | unresolved |
| Wikidata 268 MB | 1 | rapidgzip | 0.786 \[0.746, 0.828\] | 1.00 | 364 | 1.024 \[0.933, 1.123\] | unresolved |
| Wikidata 268 MB | 1 | zlib-ng | 0.784 \[0.748, 0.821\] | 0.99 | 296 | 1.027 \[0.948, 1.112\] | unresolved |
| Wikidata 268 MB | 1 | rust-djinn | 0.605 \[0.573, 0.639\] | 1.00 | 297 | 1.330 \[1.202, 1.471\] | ahead |
| Wikidata 268 MB | 1 | zune-inflate | 0.518 \[0.491, 0.547\] | 1.00 | 296 | 1.553 \[1.406, 1.714\] | ahead |
| Wikidata 268 MB | 2 | upigz | 1.309 \[1.233, 1.390\] | 2.31 | 335 |  |  |
| Wikidata 268 MB | 2 | rapidgzip | 1.087 \[1.034, 1.143\] | 1.96 | 425 | 1.204 \[1.124, 1.290\] | ahead |
| Wikidata 268 MB | 2 | gzippy | 0.918 \[0.837, 1.007\] | 0.99 | 302 | 1.426 \[1.225, 1.660\] | ahead |
| Wikidata 268 MB | 2 | rapidgzip-rust | 0.896 \[0.853, 0.941\] | 2.31 | 382 | 1.461 \[1.266, 1.686\] | ahead |
| Wikidata 268 MB | 4 | upigz | 1.878 \[1.719, 2.051\] | 3.59 | 353 |  |  |
| Wikidata 268 MB | 4 | rapidgzip-rust | 1.152 \[1.110, 1.195\] | 3.37 | 448 | 1.630 \[1.454, 1.828\] | ahead |
| Wikidata 268 MB | 4 | rapidgzip | 1.132 \[1.046, 1.226\] | 3.28 | 571 | 1.658 \[1.447, 1.901\] | ahead |
| Wikidata 268 MB | 4 | gzippy | 0.960 \[0.914, 1.007\] | 0.99 | 302 | 1.957 \[1.646, 2.326\] | ahead |
| Wikidata 1.34 GB | 1 | libdeflate | 1.108 \[0.901, 1.364\] | 1.00 | 1,467 | 0.742 \[0.498, 1.105\] | withheld |
| Wikidata 1.34 GB | 1 | gzippy | 1.041 \[0.976, 1.111\] | 1.00 | 1,474 | 0.789 \[0.631, 0.987\] | withheld |
| Wikidata 1.34 GB | 1 | ISA-L | 0.997 \[0.857, 1.161\] | 1.00 | 1,468 | 0.824 \[0.715, 0.950\] | withheld |
| Wikidata 1.34 GB | 1 | zlib-rs | 0.863 \[0.837, 0.889\] | 1.00 | 1,468 | 0.953 \[0.710, 1.279\] | withheld |
| Wikidata 1.34 GB | 1 | rapidgzip-rust | 0.848 \[0.807, 0.891\] | 1.00 | 1,474 | 0.969 \[0.682, 1.378\] | withheld |
| Wikidata 1.34 GB | 1 | upigz | 0.822 \[0.716, 0.944\] | 1.20 | 1,479 |  |  |
| Wikidata 1.34 GB | 1 | zlib-ng | 0.806 \[0.740, 0.878\] | 1.00 | 1,467 | 1.020 \[0.664, 1.567\] | withheld |
| Wikidata 1.34 GB | 1 | rapidgzip | 0.774 \[0.585, 1.024\] | 1.00 | 1,544 | 1.062 \[0.729, 1.547\] | withheld |
| Wikidata 1.34 GB | 1 | zune-inflate | 0.553 \[0.539, 0.567\] | 1.00 | 1,468 | 1.487 \[1.089, 2.030\] | withheld |
| Wikidata 1.34 GB | 2 | upigz | 1.530 \[1.275, 1.838\] | 2.37 | 1,498 |  |  |
| Wikidata 1.34 GB | 2 | rapidgzip | 1.238 \[1.101, 1.391\] | 1.99 | 1,637 | 1.237 \[0.942, 1.623\] | withheld |
| Wikidata 1.34 GB | 2 | gzippy | 1.062 \[1.028, 1.098\] | 1.00 | 1,474 | 1.441 \[0.957, 2.168\] | withheld |
| Wikidata 1.34 GB | 2 | rapidgzip-rust | 1.041 \[0.870, 1.247\] | 2.38 | 1,552 | 1.470 \[1.085, 1.991\] | withheld |
| Wikidata 1.34 GB | 4 | upigz | 2.334 \[2.070, 2.632\] | 3.74 | 1,528 |  |  |
| Wikidata 1.34 GB | 4 | rapidgzip-rust | 1.386 \[1.283, 1.497\] | 3.57 | 1,625 | 1.685 \[1.458, 1.947\] | withheld |
| Wikidata 1.34 GB | 4 | rapidgzip | 1.375 \[1.218, 1.552\] | 3.41 | 1,799 | 1.698 \[1.550, 1.859\] | withheld |
| Wikidata 1.34 GB | 4 | gzippy | 1.026 \[0.895, 1.176\] | 1.00 | 1,474 | 2.275 \[1.847, 2.803\] | withheld |
| Silesia 212 MB | 1 | libdeflate | 0.806 \[0.762, 0.852\] | 1.00 | 269 | 0.617 \[0.557, 0.684\] | withheld |
| Silesia 212 MB | 1 | ISA-L | 0.699 \[0.660, 0.740\] | 1.00 | 269 | 0.711 \[0.654, 0.773\] | withheld |
| Silesia 212 MB | 1 | gzippy | 0.667 \[0.624, 0.714\] | 1.00 | 281 | 0.744 \[0.664, 0.834\] | withheld |
| Silesia 212 MB | 1 | rapidgzip | 0.589 \[0.551, 0.630\] | 1.00 | 317 | 0.843 \[0.783, 0.907\] | withheld |
| Silesia 212 MB | 1 | zlib-rs | 0.562 \[0.544, 0.581\] | 1.00 | 269 | 0.884 \[0.832, 0.939\] | withheld |
| Silesia 212 MB | 1 | rapidgzip-rust | 0.557 \[0.544, 0.570\] | 1.00 | 275 | 0.893 \[0.838, 0.951\] | withheld |
| Silesia 212 MB | 1 | zlib-ng | 0.518 \[0.491, 0.547\] | 1.00 | 269 | 0.959 \[0.923, 0.997\] | withheld |
| Silesia 212 MB | 1 | rust-djinn | 0.517 \[0.503, 0.532\] | 1.00 | 270 | 0.960 \[0.887, 1.040\] | withheld |
| Silesia 212 MB | 1 | upigz | 0.497 \[0.477, 0.517\] | 1.13 | 284 |  |  |
| Silesia 212 MB | 1 | zune-inflate | 0.404 \[0.383, 0.426\] | 1.00 | 269 | 1.230 \[1.165, 1.300\] | withheld |
| Silesia 212 MB | 2 | upigz | 0.895 \[0.819, 0.978\] | 2.19 | 302 |  |  |
| Silesia 212 MB | 2 | rapidgzip | 0.888 \[0.829, 0.952\] | 1.95 | 355 | 1.008 \[0.914, 1.112\] | withheld |
| Silesia 212 MB | 2 | rapidgzip-rust | 0.707 \[0.667, 0.749\] | 2.11 | 323 | 1.267 \[1.142, 1.405\] | withheld |
| Silesia 212 MB | 2 | gzippy | 0.667 \[0.632, 0.705\] | 1.00 | 281 | 1.342 \[1.136, 1.584\] | withheld |
| Silesia 212 MB | 4 | upigz | 1.378 \[1.267, 1.499\] | 3.72 | 330 |  |  |
| Silesia 212 MB | 4 | rapidgzip | 1.230 \[1.143, 1.325\] | 3.30 | 407 | 1.120 \[0.998, 1.257\] | withheld |
| Silesia 212 MB | 4 | gzippy | 1.020 \[0.935, 1.114\] | 3.42 | 417 | 1.351 \[1.237, 1.474\] | withheld |
| Silesia 212 MB | 4 | rapidgzip-rust | 0.978 \[0.912, 1.048\] | 3.19 | 370 | 1.409 \[1.278, 1.555\] | withheld |

upigz against its own duplicate: Wikidata 268 MB 0.998 \[0.951, 1.047\]; Wikidata 1.34 GB 0.993 \[0.873, 1.130\]; Silesia 212 MB 0.957 \[0.908, 1.009\].

#### Bounded streaming

| File | Workers | Decoder | GB/s \[95%\] | CPUs | Peak MiB | upigz over it | Verdict on upigz |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Wikidata 268 MB | 1 | gzippy | 1.289 \[1.213, 1.370\] | 1.00 | 46 | 0.626 \[0.572, 0.684\] | withheld |
| Wikidata 268 MB | 1 | ISA-L | 1.281 \[1.198, 1.370\] | 1.00 | 40 | 0.630 \[0.570, 0.696\] | withheld |
| Wikidata 268 MB | 1 | rapidgzip-rust | 1.004 \[0.961, 1.049\] | 1.00 | 46 | 0.804 \[0.739, 0.875\] | withheld |
| Wikidata 268 MB | 1 | rapidgzip | 0.989 \[0.929, 1.053\] | 1.00 | 108 | 0.816 \[0.713, 0.933\] | withheld |
| Wikidata 268 MB | 1 | zlib-rs | 0.981 \[0.915, 1.052\] | 1.00 | 41 | 0.822 \[0.756, 0.895\] | withheld |
| Wikidata 268 MB | 1 | zlib-ng | 0.951 \[0.894, 1.012\] | 1.00 | 40 | 0.848 \[0.770, 0.934\] | withheld |
| Wikidata 268 MB | 1 | upigz | 0.807 \[0.759, 0.857\] | 1.00 | 51 |  |  |
| Wikidata 268 MB | 2 | upigz | 1.375 \[1.288, 1.467\] | 1.98 | 62 |  |  |
| Wikidata 268 MB | 2 | gzippy | 1.328 \[1.280, 1.377\] | 1.00 | 46 | 1.036 \[0.929, 1.154\] | withheld |
| Wikidata 268 MB | 2 | rapidgzip | 1.226 \[1.142, 1.316\] | 1.95 | 189 | 1.122 \[0.997, 1.261\] | withheld |
| Wikidata 268 MB | 2 | rapidgzip-rust | 0.907 \[0.860, 0.956\] | 2.08 | 129 | 1.516 \[1.343, 1.711\] | withheld |
| Wikidata 268 MB | 4 | upigz | 2.392 \[2.294, 2.495\] | 3.81 | 97 |  |  |
| Wikidata 268 MB | 4 | rapidgzip-rust | 1.421 \[1.367, 1.478\] | 3.55 | 202 | 1.683 \[1.580, 1.793\] | withheld |
| Wikidata 268 MB | 4 | rapidgzip | 1.331 \[1.247, 1.421\] | 3.50 | 319 | 1.797 \[1.647, 1.961\] | withheld |
| Wikidata 268 MB | 4 | gzippy | 1.327 \[1.257, 1.401\] | 1.00 | 46 | 1.803 \[1.597, 2.036\] | withheld |
| Wikidata 1.34 GB | 1 | ISA-L | 1.356 \[1.230, 1.494\] | 1.00 | 188 | 0.645 \[0.520, 0.800\] | withheld |
| Wikidata 1.34 GB | 1 | gzippy | 1.326 \[1.133, 1.551\] | 1.00 | 194 | 0.659 \[0.463, 0.939\] | withheld |
| Wikidata 1.34 GB | 1 | zlib-rs | 1.085 \[0.999, 1.180\] | 1.00 | 188 | 0.805 \[0.668, 0.972\] | withheld |
| Wikidata 1.34 GB | 1 | rapidgzip | 1.082 \[1.002, 1.169\] | 1.00 | 264 | 0.808 \[0.691, 0.945\] | withheld |
| Wikidata 1.34 GB | 1 | zlib-ng | 1.047 \[0.964, 1.136\] | 1.00 | 188 | 0.835 \[0.707, 0.987\] | withheld |
| Wikidata 1.34 GB | 1 | rapidgzip-rust | 1.036 \[0.895, 1.200\] | 1.00 | 194 | 0.844 \[0.597, 1.192\] | withheld |
| Wikidata 1.34 GB | 1 | upigz | 0.874 \[0.861, 0.888\] | 1.00 | 199 |  |  |
| Wikidata 1.34 GB | 2 | upigz | 1.472 \[1.196, 1.812\] | 2.00 | 218 |  |  |
| Wikidata 1.34 GB | 2 | rapidgzip | 1.441 \[1.383, 1.502\] | 1.99 | 377 | 1.021 \[0.645, 1.616\] | withheld |
| Wikidata 1.34 GB | 2 | gzippy | 1.386 \[1.291, 1.488\] | 1.00 | 194 | 1.062 \[0.632, 1.786\] | withheld |
| Wikidata 1.34 GB | 2 | rapidgzip-rust | 1.071 \[0.933, 1.230\] | 2.11 | 280 | 1.374 \[0.893, 2.116\] | withheld |
| Wikidata 1.34 GB | 4 | upigz | 2.957 \[2.485, 3.519\] | 3.94 | 239 |  |  |
| Wikidata 1.34 GB | 4 | rapidgzip-rust | 1.749 \[1.623, 1.885\] | 3.82 | 363 | 1.690 \[1.197, 2.387\] | withheld |
| Wikidata 1.34 GB | 4 | rapidgzip | 1.613 \[1.440, 1.806\] | 3.85 | 556 | 1.834 \[1.268, 2.652\] | withheld |
| Wikidata 1.34 GB | 4 | gzippy | 1.370 \[1.227, 1.529\] | 1.00 | 194 | 2.158 \[1.761, 2.645\] | withheld |
| Silesia 212 MB | 1 | ISA-L | 0.881 \[0.851, 0.912\] | 1.00 | 67 | 0.563 \[0.498, 0.637\] | withheld |
| Silesia 212 MB | 1 | gzippy | 0.854 \[0.807, 0.904\] | 1.00 | 79 | 0.581 \[0.508, 0.665\] | withheld |
| Silesia 212 MB | 1 | rapidgzip | 0.713 \[0.676, 0.753\] | 1.00 | 119 | 0.695 \[0.578, 0.837\] | withheld |
| Silesia 212 MB | 1 | zlib-rs | 0.652 \[0.623, 0.683\] | 1.00 | 67 | 0.760 \[0.673, 0.859\] | withheld |
| Silesia 212 MB | 1 | rapidgzip-rust | 0.640 \[0.614, 0.668\] | 1.00 | 73 | 0.775 \[0.695, 0.864\] | withheld |
| Silesia 212 MB | 1 | zlib-ng | 0.604 \[0.581, 0.628\] | 1.00 | 67 | 0.821 \[0.719, 0.938\] | withheld |
| Silesia 212 MB | 1 | upigz | 0.496 \[0.457, 0.538\] | 1.00 | 82 |  |  |
| Silesia 212 MB | 2 | rapidgzip | 1.025 \[0.922, 1.139\] | 1.96 | 166 | 0.828 \[0.680, 1.008\] | withheld |
| Silesia 212 MB | 2 | gzippy | 0.870 \[0.849, 0.893\] | 1.00 | 79 | 0.975 \[0.829, 1.146\] | withheld |
| Silesia 212 MB | 2 | upigz | 0.848 \[0.773, 0.932\] | 1.97 | 108 |  |  |
| Silesia 212 MB | 2 | rapidgzip-rust | 0.750 \[0.714, 0.788\] | 2.01 | 156 | 1.131 \[0.971, 1.318\] | withheld |
| Silesia 212 MB | 4 | rapidgzip | 1.568 \[1.436, 1.713\] | 3.68 | 208 | 0.990 \[0.836, 1.171\] | withheld |
| Silesia 212 MB | 4 | upigz | 1.552 \[1.380, 1.745\] | 3.77 | 126 |  |  |
| Silesia 212 MB | 4 | gzippy | 1.333 \[1.220, 1.457\] | 3.77 | 250 | 1.164 \[1.039, 1.305\] | withheld |
| Silesia 212 MB | 4 | rapidgzip-rust | 1.120 \[1.071, 1.172\] | 3.40 | 192 | 1.385 \[1.203, 1.595\] | withheld |

upigz against its own duplicate: Wikidata 268 MB 1.021 \[0.931, 1.120\]; Wikidata 1.34 GB 0.958 \[0.854, 1.074\]; Silesia 212 MB 1.020 \[0.948, 1.099\].

#### rapidgzip without --verify: not ranked

Its default skips the CRC-32, and it returned success with wrong bytes on damaged files, so it isn't a compatible competitor. It was timed in the same rounds as the CLI rows.

| File | Workers | Decoder | GB/s \[95%\] | CPUs | Peak MiB | upigz over it | Verdict on upigz |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Wikidata 268 MB | 1 | rapidgzip | 0.980 \[0.916, 1.049\] | 1.00 | 71 | 0.794 \[0.741, 0.850\] | withheld |
| Wikidata 268 MB | 2 | rapidgzip | 1.233 \[1.167, 1.302\] | 1.92 | 145 | 0.996 \[0.912, 1.089\] | withheld |
| Wikidata 268 MB | 4 | rapidgzip | 1.340 \[1.273, 1.411\] | 3.47 | 298 | 1.590 \[1.453, 1.740\] | withheld |
| Wikidata 1.34 GB | 1 | rapidgzip | 1.102 \[1.049, 1.159\] | 1.00 | 79 | 0.741 \[0.715, 0.768\] | withheld |
| Wikidata 1.34 GB | 2 | rapidgzip | 1.460 \[1.364, 1.562\] | 1.98 | 185 | 1.035 \[0.890, 1.203\] | withheld |
| Wikidata 1.34 GB | 4 | rapidgzip | 1.722 \[1.611, 1.841\] | 3.83 | 375 | 1.511 \[1.239, 1.842\] | withheld |
| Silesia 212 MB | 1 | rapidgzip | 0.722 \[0.685, 0.761\] | 1.00 | 55 | 0.670 \[0.642, 0.701\] | withheld |
| Silesia 212 MB | 2 | rapidgzip | 1.052 \[0.989, 1.119\] | 1.94 | 93 | 0.736 \[0.626, 0.867\] | withheld |
| Silesia 212 MB | 4 | rapidgzip | 1.513 \[1.370, 1.671\] | 3.59 | 148 | 0.839 \[0.778, 0.905\] | withheld |
