# Competitor comparison

## Scaling against alternatives

**upigz 0.1.5** · Intel Core i9-10900K, 10 cores, 20 threads · 1 January 2027 · [receipt](<https://github.com/lmmx/upigz/blob/4bc2730a799e22d4bca6ed25a292f116414dfcad/i9-compete-0-1-5/20261231T232454Z.tar.gz>)

This chart needs JavaScript. The matrix and bars below don't.

## The whole picture

Each square is upigz's speed against the **fastest other decoder** in that test, given the same number of workers.

Test [**1 worker****0/9 clear leads**40/68 matched wins](<#i9-0-1-5-1>) [**4 workers****7/9 clear leads**27/31 matched wins](<#i9-0-1-5-4>) [**10 workers****8/9 clear leads**29/31 matched wins](<#i9-0-1-5-10>) [**20 workers****8/9 clear leads**29/31 matched wins](<#i9-0-1-5-20>)

CLI end-to-end

Wikidata 268 MB [**−11%****\#3 / 13***vs* gzippy](<#i9-0-1-5-1-cli-wd-256>) [**\+46%****\#1 / 6***vs* rapidgzip-rust](<#i9-0-1-5-4-cli-wd-256>) [**\+93%****\#1 / 6***vs* gzippy](<#i9-0-1-5-10-cli-wd-256>) [**\+87%****\#1 / 6***vs* gzippy](<#i9-0-1-5-20-cli-wd-256>)

Wikidata 1.34 GB [**−12%****\#3 / 6***vs* gzippy](<#i9-0-1-5-1-cli-wd-race>) [**\+35%****\#1 / 4***vs* rapidgzip-rust](<#i9-0-1-5-4-cli-wd-race>) [**\+77%****\#1 / 4***vs* gzippy](<#i9-0-1-5-10-cli-wd-race>) [**\+86%****\#1 / 4***vs* gzippy](<#i9-0-1-5-20-cli-wd-race>)

Silesia 212 MB [**−18%****\#5 / 13***vs* ISA-L](<#i9-0-1-5-1-cli-silesia>) [**−14%****\#2 / 6***vs* rapidgzip](<#i9-0-1-5-4-cli-silesia>) [**−5%****\#3 / 6***vs* rapidgzip](<#i9-0-1-5-10-cli-silesia>) [**−3%****\#3 / 6***vs* gzippy](<#i9-0-1-5-20-cli-silesia>)

Fresh whole output

Wikidata 268 MB [**−17%****\#4 / 10***vs* libdeflate](<#i9-0-1-5-1-fresh-wd-256>) [**\+91%****\#1 / 4***vs* rapidgzip-rust](<#i9-0-1-5-4-fresh-wd-256>) [**\+297%****\#1 / 4***vs* gzippy](<#i9-0-1-5-10-fresh-wd-256>) [**\+377%****\#1 / 4***vs* gzippy](<#i9-0-1-5-20-fresh-wd-256>)

Wikidata 1.34 GB [**−16%****\#3 / 6***vs* libdeflate](<#i9-0-1-5-1-fresh-wd-race>) [**\+80%****\#1 / 4***vs* rapidgzip-rust](<#i9-0-1-5-4-fresh-wd-race>) [**\+268%****\#1 / 4***vs* gzippy](<#i9-0-1-5-10-fresh-wd-race>) [**\+408%****\#1 / 4***vs* rapidgzip](<#i9-0-1-5-20-fresh-wd-race>)

Silesia 212 MB [**−19%****\#4 / 10***vs* libdeflate](<#i9-0-1-5-1-fresh-silesia>) [**\+13%****\#1 / 4***vs* rapidgzip](<#i9-0-1-5-4-fresh-silesia>) [**\+63%****\#1 / 4***vs* rapidgzip](<#i9-0-1-5-10-fresh-silesia>) [**\+101%****\#1 / 4***vs* rapidgzip](<#i9-0-1-5-20-fresh-silesia>)

Bounded streaming

Wikidata 268 MB [**−7%****\#3 / 7***vs* gzippy](<#i9-0-1-5-1-stream-wd-256>) [**\+75%****\#1 / 4***vs* rapidgzip-rust](<#i9-0-1-5-4-stream-wd-256>) [**\+175%****\#1 / 4***vs* gzippy](<#i9-0-1-5-10-stream-wd-256>) [**\+171%****\#1 / 4***vs* gzippy](<#i9-0-1-5-20-stream-wd-256>)

Wikidata 1.34 GB [**−8%****\#3 / 5***vs* gzippy](<#i9-0-1-5-1-stream-wd-race>) [**\+66%****\#1 / 4***vs* rapidgzip-rust](<#i9-0-1-5-4-stream-wd-race>) [**\+170%****\#1 / 4***vs* gzippy](<#i9-0-1-5-10-stream-wd-race>) [**\+200%****\#1 / 4***vs* gzippy](<#i9-0-1-5-20-stream-wd-race>)

Silesia 212 MB [**−11%****\#3 / 7***vs* ISA-L](<#i9-0-1-5-1-stream-silesia>) [**\+3%****\#1 / 4***vs* rapidgzip](<#i9-0-1-5-4-stream-silesia>) [**\+25%****\#1 / 4***vs* rapidgzip](<#i9-0-1-5-10-stream-silesia>) [**\+29%****\#1 / 4***vs* rapidgzip](<#i9-0-1-5-20-stream-silesia>)

**\#1 / 6** is upigz's rank among the six decoders measured there. **Grey** means that the measurement can't separate upigz from that rival. A **clear lead** is an interval wholly above the rival, by at least 5% on average. A **matched win** is the same against any one decoder. Select a square for its bars.

The matrix shows four of the twenty worker counts. **From 2 workers up, upigz 0.1.5 clearly leads every Wikidata test,** and from 5 up every test but one. The exception is the command on Silesia, a mix of text, programs and images: rapidgzip is ahead up to 12 workers, bar a tie at 9, and above 12 nothing separates upigz from the fastest. **With 1 worker, 0.1.5 leads nothing.** gzippy, ISA-L or libdeflate is the fastest there, and 0.1.5 is 7 to 19% slower. 0.1.6 changes that.

## 0.1.6 with 1 worker

0.1.6 decodes faster with 1 worker, and was timed against those three decoders in one run. **It leads both streaming tests and the command on Wikidata clearly, and the command on Silesia by about 1%. Into a new buffer, libdeflate is still about 1% faster.** Decoded GB/s, with the fastest rival in bold:

|  | upigz 0.1.5 | upigz 0.1.6 | libdeflate 1.27 | ISA-L 2.32.1 | gzippy 1.1.2 | 0.1.6 against the fastest |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| CLI, Wikidata | 1.48 | 1.79 | 1.26 | 1.63 | **1.65** | \+8.1% \[+7.3, +9.0\] |
| CLI, Silesia | 0.91 | 1.13 | 0.89 | **1.11** | 1.09 | \+1.4% \[+0.7, +2.1\] |
| Fresh, Wikidata | 1.21 | 1.41 | **1.43** | 1.20 | 1.22 | −1.5% \[−2.1, −0.8\] |
| Fresh, Silesia | 0.84 | 1.02 | **1.03** | 0.91 | 0.89 | −0.8% \[−1.5, −0.2\] |
| Streaming, Wikidata | 1.55 | 1.92 | no such call | 1.64 | **1.72** | \+11.7% \[+10.4, +13.0\] |
| Streaming, Silesia | 1.01 | 1.29 | no such call | **1.15** | 1.14 | \+12.3% \[+11.6, +13.1\] |

[The run](<https://github.com/lmmx/upigz/blob/master/docs/journal/2027-01-01-i9-qual-0.1.6/result.md>) is the one that qualified 0.1.6. It used the rivals' programs from the comparison above, on the same machine. In the comparison, one of these three was the fastest in each of these six tests. The other ten decoders and the 1.34 GB file weren't timed again. With 4 to 20 workers 0.1.6's times were within 1% of 0.1.5's, so the squares above for those counts still describe it closely.

## Compare the decoders

Each decoder keeps its colour throughout. Select one to pick it out, and any row for its wall time, CPU time, memory and interval. A decoder with one decoding thread is a fixed reference: it can't use more workers, so it never counts as a rival above 1. None of them is as fast as upigz with 2.

Decoded GB/s, higher is better. The bars for one worker count are on one scale. The percentage is upigz against the fastest rival.

### 1 requested worker upigz clearly leads 0 of 9

#### CLI end-to-end  
Wikidata 268 MB

1. gzippy1.65
2. ISA-L1.62
3. upigz1.46**−11%**
4. rapidgzip-rust1.45
5. rapidgzip1.32
6. libdeflate1.26
7. GNU gzip0.82
8. pigz helpers0.81
9. rust-djinn0.80
10. gzfast marker-path0.80
11. gzfast0.79
12. pigz0.76
13. riptide0.64

#### CLI end-to-end  
Wikidata 1.34 GB

1. gzippy1.77
2. ISA-L1.72
3. upigz1.56**−12%**
4. rapidgzip-rust1.55
5. rapidgzip1.48
6. libdeflate1.32

#### CLI end-to-end  
Silesia 212 MB

1. ISA-L1.11
2. gzippy1.09
3. rapidgzip0.97
4. rapidgzip-rust0.95
5. upigz0.91**−18%**
6. libdeflate0.88
7. rust-djinn0.63
8. riptide0.58
9. gzfast0.49
10. gzfast marker-path0.49
11. pigz helpers0.47
12. GNU gzip0.46
13. pigz0.46

#### Fresh whole output  
Wikidata 268 MB

1. libdeflate1.43
2. gzippy1.22
3. ISA-L1.20
4. upigz1.19**−17%**
5. zlib-rs1.11
6. zlib-ng1.09
7. rapidgzip-rust1.09
8. rapidgzip0.97
9. rust-djinn0.85
10. zune-inflate0.73

#### Fresh whole output  
Wikidata 1.34 GB

1. libdeflate1.49
2. gzippy1.27
3. upigz1.25**−16%**
4. ISA-L1.24
5. rapidgzip-rust1.13
6. rapidgzip1.05

#### Fresh whole output  
Silesia 212 MB

1. libdeflate1.02
2. ISA-L0.91
3. gzippy0.88
4. upigz0.83**−19%**
5. rapidgzip0.79
6. zlib-rs0.78
7. rapidgzip-rust0.78
8. zlib-ng0.77
9. rust-djinn0.69
10. zune-inflate0.56

#### Bounded streaming  
Wikidata 268 MB

1. gzippy1.71
2. ISA-L1.62
3. upigz1.58**−7%**
4. rapidgzip-rust1.46
5. zlib-rs1.45
6. zlib-ng1.43
7. rapidgzip1.32

#### Bounded streaming  
Wikidata 1.34 GB

1. gzippy1.83
2. ISA-L1.71
3. upigz1.68**−8%**
4. rapidgzip-rust1.56
5. rapidgzip1.46

#### Bounded streaming  
Silesia 212 MB

1. ISA-L1.13
2. gzippy1.12
3. upigz1.01**−11%**
4. rapidgzip0.99
5. rapidgzip-rust0.95
6. zlib-rs0.94
7. zlib-ng0.91

### 4 requested workers upigz clearly leads 7 of 9

#### CLI end-to-end  
Wikidata 268 MB

1. upigz3.40**\+46%**
2. rapidgzip-rust2.33
3. rapidgzip1.89
4. gzippy1.65
5. riptide1.31
6. gzfast marker-path0.50

#### CLI end-to-end  
Wikidata 1.34 GB

1. upigz3.81**\+35%**
2. rapidgzip-rust2.83
3. rapidgzip2.19
4. gzippy1.77

#### CLI end-to-end  
Silesia 212 MB

1. rapidgzip2.10
2. upigz1.81**−14%**
3. rapidgzip-rust1.80
4. gzippy1.77
5. riptide1.09
6. gzfast marker-path0.25

#### Fresh whole output  
Wikidata 268 MB

1. upigz3.51**\+91%**
2. rapidgzip-rust1.84
3. rapidgzip1.69
4. gzippy1.22

#### Fresh whole output  
Wikidata 1.34 GB

1. upigz3.80**\+80%**
2. rapidgzip-rust2.12
3. rapidgzip1.98
4. gzippy1.27

#### Fresh whole output  
Silesia 212 MB

1. upigz2.09**\+13%**
2. rapidgzip1.85
3. rapidgzip-rust1.58
4. gzippy1.51

#### Bounded streaming  
Wikidata 268 MB

1. upigz4.24**\+75%**
2. rapidgzip-rust2.42
3. rapidgzip1.93
4. gzippy1.71

#### Bounded streaming  
Wikidata 1.34 GB

1. upigz4.76**\+66%**
2. rapidgzip-rust2.87
3. rapidgzip2.20
4. gzippy1.83

#### Bounded streaming  
Silesia 212 MB

1. upigz2.29**\+3%**
2. rapidgzip2.22
3. gzippy1.88
4. rapidgzip-rust1.87

### 10 requested workers upigz clearly leads 8 of 9

#### CLI end-to-end  
Wikidata 268 MB

1. upigz6.03**\+93%**
2. gzippy3.13
3. rapidgzip2.73
4. rapidgzip-rust2.56
5. riptide2.04
6. gzfast marker-path0.59

#### CLI end-to-end  
Wikidata 1.34 GB

1. upigz6.79**\+77%**
2. gzippy3.83
3. rapidgzip3.72
4. rapidgzip-rust3.15

#### CLI end-to-end  
Silesia 212 MB

1. rapidgzip2.94
2. gzippy2.89
3. upigz2.79**−5%**
4. rapidgzip-rust2.30
5. riptide1.84
6. gzfast marker-path0.30

#### Fresh whole output  
Wikidata 268 MB

1. upigz7.61**\+297%**
2. gzippy1.92
3. rapidgzip1.79
4. rapidgzip-rust1.79

#### Fresh whole output  
Wikidata 1.34 GB

1. upigz8.35**\+268%**
2. gzippy2.27
3. rapidgzip2.26
4. rapidgzip-rust2.03

#### Fresh whole output  
Silesia 212 MB

1. upigz3.83**\+63%**
2. rapidgzip2.35
3. gzippy2.02
4. rapidgzip-rust1.65

#### Bounded streaming  
Wikidata 268 MB

1. upigz9.27**\+175%**
2. gzippy3.37
3. rapidgzip2.86
4. rapidgzip-rust2.70

#### Bounded streaming  
Wikidata 1.34 GB

1. upigz10.73**\+170%**
2. gzippy3.97
3. rapidgzip3.82
4. rapidgzip-rust3.24

#### Bounded streaming  
Silesia 212 MB

1. upigz4.15**\+25%**
2. rapidgzip3.32
3. gzippy3.19
4. rapidgzip-rust2.54

### 20 requested workers upigz clearly leads 8 of 9

#### CLI end-to-end  
Wikidata 268 MB

1. upigz6.37**\+87%**
2. gzippy3.40
3. rapidgzip3.12
4. rapidgzip-rust2.47
5. riptide2.05
6. gzfast marker-path0.57

#### CLI end-to-end  
Wikidata 1.34 GB

1. upigz7.39**\+86%**
2. gzippy3.98
3. rapidgzip3.77
4. rapidgzip-rust3.08

#### CLI end-to-end  
Silesia 212 MB

1. gzippy3.05
2. rapidgzip3.02
3. upigz2.96**−3%**
4. rapidgzip-rust2.37
5. riptide2.05
6. gzfast marker-path0.29

#### Fresh whole output  
Wikidata 268 MB

1. upigz9.03**\+377%**
2. gzippy1.89
3. rapidgzip1.86
4. rapidgzip-rust1.73

#### Fresh whole output  
Wikidata 1.34 GB

1. upigz10.63**\+408%**
2. rapidgzip2.09
3. gzippy2.09
4. rapidgzip-rust2.02

#### Fresh whole output  
Silesia 212 MB

1. upigz4.56**\+101%**
2. rapidgzip2.27
3. gzippy1.89
4. rapidgzip-rust1.77

#### Bounded streaming  
Wikidata 268 MB

1. upigz10.21**\+171%**
2. gzippy3.76
3. rapidgzip3.42
4. rapidgzip-rust2.62

#### Bounded streaming  
Wikidata 1.34 GB

1. upigz12.21**\+200%**
2. gzippy4.07
3. rapidgzip3.91
4. rapidgzip-rust3.20

#### Bounded streaming  
Silesia 212 MB

1. upigz4.54**\+29%**
2. rapidgzip3.52
3. gzippy3.39
4. rapidgzip-rust2.61

**Every figure, interval and verdict**

#### CLI end-to-end

| File | Workers | Decoder | GB/s \[95%\] | CPUs | Peak MiB | upigz over it | Verdict on upigz |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Wikidata 268 MB | 1 | gzippy | 1.647 \[1.634, 1.661\] | 1.00 | 24 | 0.888 \[0.873, 0.904\] | behind |
| Wikidata 268 MB | 1 | ISA-L | 1.620 \[1.611, 1.630\] | 1.00 | 4 | 0.903 \[0.887, 0.919\] | behind |
| Wikidata 268 MB | 1 | upigz | 1.464 \[1.454, 1.474\] | 1.00 | 40 |  |  |
| Wikidata 268 MB | 1 | rapidgzip-rust | 1.450 \[1.441, 1.460\] | 1.00 | 9 | 1.009 \[0.989, 1.030\] | level |
| Wikidata 268 MB | 1 | rapidgzip | 1.316 \[1.308, 1.324\] | 1.00 | 71 | 1.112 \[1.087, 1.138\] | ahead |
| Wikidata 268 MB | 1 | libdeflate | 1.261 \[1.255, 1.268\] | 1.00 | 295 | 1.160 \[1.140, 1.181\] | ahead |
| Wikidata 268 MB | 1 | GNU gzip | 0.820 \[0.816, 0.823\] | 1.00 | 2 | 1.785 \[1.761, 1.809\] | ahead |
| Wikidata 268 MB | 1 | pigz helpers | 0.812 \[0.811, 0.813\] | 1.28 | 2 | 1.802 \[1.777, 1.827\] | ahead |
| Wikidata 268 MB | 1 | rust-djinn | 0.801 \[0.799, 0.803\] | 1.00 | 297 | 1.827 \[1.796, 1.859\] | ahead |
| Wikidata 268 MB | 1 | gzfast marker-path | 0.796 \[0.793, 0.798\] | 1.00 | 12 | 1.840 \[1.814, 1.866\] | ahead |
| Wikidata 268 MB | 1 | gzfast | 0.795 \[0.793, 0.797\] | 1.00 | 12 | 1.841 \[1.814, 1.869\] | ahead |
| Wikidata 268 MB | 1 | pigz | 0.763 \[0.760, 0.766\] | 1.00 | 2 | 1.918 \[1.885, 1.951\] | ahead |
| Wikidata 268 MB | 1 | riptide | 0.641 \[0.639, 0.644\] | 1.95 | 586 | 2.282 \[2.248, 2.317\] | ahead |
| Wikidata 268 MB | 2 | upigz | 2.056 \[2.043, 2.068\] | 1.88 | 54 |  |  |
| Wikidata 268 MB | 2 | gzippy | 1.646 \[1.630, 1.662\] | 1.00 | 24 | 1.249 \[1.210, 1.288\] | ahead |
| Wikidata 268 MB | 2 | rapidgzip | 1.621 \[1.610, 1.631\] | 1.93 | 148 | 1.268 \[1.244, 1.293\] | ahead |
| Wikidata 268 MB | 2 | rapidgzip-rust | 1.506 \[1.494, 1.518\] | 2.02 | 84 | 1.365 \[1.337, 1.394\] | ahead |
| Wikidata 268 MB | 2 | riptide | 0.819 \[0.817, 0.822\] | 2.57 | 602 | 2.509 \[2.475, 2.542\] | ahead |
| Wikidata 268 MB | 2 | gzfast marker-path | 0.332 \[0.332, 0.333\] | 1.67 | 106 | 6.188 \[6.105, 6.272\] | ahead |
| Wikidata 268 MB | 3 | upigz | 2.763 \[2.756, 2.771\] | 2.59 | 63 |  |  |
| Wikidata 268 MB | 3 | rapidgzip-rust | 1.968 \[1.957, 1.978\] | 2.95 | 134 | 1.404 \[1.386, 1.423\] | ahead |
| Wikidata 268 MB | 3 | rapidgzip | 1.719 \[1.713, 1.725\] | 2.75 | 213 | 1.608 \[1.594, 1.621\] | ahead |
| Wikidata 268 MB | 3 | gzippy | 1.636 \[1.625, 1.648\] | 1.00 | 24 | 1.689 \[1.663, 1.715\] | ahead |
| Wikidata 268 MB | 3 | riptide | 1.079 \[1.075, 1.083\] | 3.44 | 594 | 2.561 \[2.535, 2.588\] | ahead |
| Wikidata 268 MB | 3 | gzfast marker-path | 0.448 \[0.447, 0.450\] | 2.37 | 171 | 6.165 \[6.111, 6.219\] | ahead |
| Wikidata 268 MB | 4 | upigz | 3.400 \[3.391, 3.410\] | 3.20 | 65 |  |  |
| Wikidata 268 MB | 4 | rapidgzip-rust | 2.330 \[2.314, 2.345\] | 3.80 | 170 | 1.460 \[1.438, 1.481\] | ahead |
| Wikidata 268 MB | 4 | rapidgzip | 1.890 \[1.882, 1.899\] | 3.42 | 270 | 1.799 \[1.779, 1.818\] | ahead |
| Wikidata 268 MB | 4 | gzippy | 1.650 \[1.639, 1.661\] | 1.00 | 24 | 2.061 \[2.035, 2.086\] | ahead |
| Wikidata 268 MB | 4 | riptide | 1.313 \[1.308, 1.319\] | 4.24 | 595 | 2.589 \[2.564, 2.615\] | ahead |
| Wikidata 268 MB | 4 | gzfast marker-path | 0.505 \[0.503, 0.506\] | 2.73 | 206 | 6.740 \[6.673, 6.808\] | ahead |
| Wikidata 268 MB | 5 | upigz | 3.879 \[3.839, 3.920\] | 3.81 | 76 |  |  |
| Wikidata 268 MB | 5 | rapidgzip-rust | 2.520 \[2.504, 2.535\] | 4.60 | 201 | 1.539 \[1.498, 1.582\] | ahead |
| Wikidata 268 MB | 5 | rapidgzip | 2.080 \[2.070, 2.090\] | 4.00 | 319 | 1.865 \[1.826, 1.905\] | ahead |
| Wikidata 268 MB | 5 | gzippy | 1.647 \[1.636, 1.657\] | 1.00 | 24 | 2.356 \[2.289, 2.425\] | ahead |
| Wikidata 268 MB | 5 | riptide | 1.416 \[1.412, 1.420\] | 4.58 | 605 | 2.739 \[2.674, 2.806\] | ahead |
| Wikidata 268 MB | 5 | gzfast marker-path | 0.543 \[0.542, 0.544\] | 3.02 | 228 | 7.142 \[6.964, 7.325\] | ahead |
| Wikidata 268 MB | 6 | upigz | 4.355 \[4.321, 4.390\] | 4.25 | 78 |  |  |
| Wikidata 268 MB | 6 | rapidgzip-rust | 2.519 \[2.502, 2.536\] | 4.59 | 199 | 1.729 \[1.687, 1.772\] | ahead |
| Wikidata 268 MB | 6 | gzippy | 2.331 \[2.303, 2.360\] | 4.75 | 344 | 1.868 \[1.803, 1.936\] | ahead |
| Wikidata 268 MB | 6 | rapidgzip | 2.270 \[2.247, 2.293\] | 4.53 | 381 | 1.919 \[1.859, 1.981\] | ahead |
| Wikidata 268 MB | 6 | riptide | 1.507 \[1.502, 1.512\] | 4.92 | 628 | 2.891 \[2.832, 2.950\] | ahead |
| Wikidata 268 MB | 6 | gzfast marker-path | 0.574 \[0.573, 0.576\] | 3.24 | 268 | 7.582 \[7.447, 7.718\] | ahead |
| Wikidata 268 MB | 7 | upigz | 4.697 \[4.654, 4.740\] | 4.68 | 87 |  |  |
| Wikidata 268 MB | 7 | gzippy | 2.633 \[2.622, 2.645\] | 5.65 | 260 | 1.784 \[1.751, 1.817\] | ahead |
| Wikidata 268 MB | 7 | rapidgzip-rust | 2.601 \[2.586, 2.617\] | 5.36 | 234 | 1.806 \[1.775, 1.836\] | ahead |
| Wikidata 268 MB | 7 | rapidgzip | 2.495 \[2.472, 2.518\] | 5.37 | 405 | 1.883 \[1.834, 1.932\] | ahead |
| Wikidata 268 MB | 7 | riptide | 1.690 \[1.683, 1.697\] | 5.54 | 668 | 2.779 \[2.726, 2.833\] | ahead |
| Wikidata 268 MB | 7 | gzfast marker-path | 0.570 \[0.568, 0.572\] | 3.27 | 294 | 8.236 \[8.075, 8.400\] | ahead |
| Wikidata 268 MB | 8 | upigz | 5.009 \[4.934, 5.084\] | 5.09 | 91 |  |  |
| Wikidata 268 MB | 8 | rapidgzip | 2.801 \[2.760, 2.842\] | 6.45 | 430 | 1.788 \[1.715, 1.864\] | ahead |
| Wikidata 268 MB | 8 | gzippy | 2.605 \[2.589, 2.621\] | 5.91 | 285 | 1.923 \[1.856, 1.993\] | ahead |
| Wikidata 268 MB | 8 | rapidgzip-rust | 2.597 \[2.583, 2.611\] | 5.33 | 238 | 1.929 \[1.867, 1.992\] | ahead |
| Wikidata 268 MB | 8 | riptide | 1.805 \[1.799, 1.811\] | 6.00 | 655 | 2.775 \[2.684, 2.868\] | ahead |
| Wikidata 268 MB | 8 | gzfast marker-path | 0.602 \[0.599, 0.605\] | 3.55 | 321 | 8.320 \[8.037, 8.614\] | ahead |
| Wikidata 268 MB | 9 | upigz | 5.178 \[5.129, 5.228\] | 5.47 | 100 |  |  |
| Wikidata 268 MB | 9 | gzippy | 3.106 \[3.057, 3.155\] | 7.23 | 380 | 1.667 \[1.585, 1.754\] | ahead |
| Wikidata 268 MB | 9 | rapidgzip | 2.819 \[2.763, 2.876\] | 6.93 | 475 | 1.837 \[1.740, 1.939\] | ahead |
| Wikidata 268 MB | 9 | rapidgzip-rust | 2.599 \[2.585, 2.613\] | 5.35 | 228 | 1.993 \[1.955, 2.031\] | ahead |
| Wikidata 268 MB | 9 | riptide | 2.101 \[2.060, 2.143\] | 7.24 | 634 | 2.465 \[2.349, 2.586\] | ahead |
| Wikidata 268 MB | 9 | gzfast marker-path | 0.600 \[0.597, 0.604\] | 3.64 | 322 | 8.625 \[8.467, 8.786\] | ahead |
| Wikidata 268 MB | 10 | upigz | 6.026 \[5.947, 6.107\] | 6.23 | 60 |  |  |
| Wikidata 268 MB | 10 | gzippy | 3.129 \[3.081, 3.177\] | 7.69 | 425 | 1.926 \[1.851, 2.004\] | ahead |
| Wikidata 268 MB | 10 | rapidgzip | 2.725 \[2.657, 2.796\] | 6.72 | 490 | 2.211 \[2.082, 2.348\] | ahead |
| Wikidata 268 MB | 10 | rapidgzip-rust | 2.560 \[2.539, 2.582\] | 5.87 | 270 | 2.354 \[2.290, 2.419\] | ahead |
| Wikidata 268 MB | 10 | riptide | 2.038 \[2.010, 2.066\] | 7.32 | 673 | 2.957 \[2.824, 3.097\] | ahead |
| Wikidata 268 MB | 10 | gzfast marker-path | 0.593 \[0.584, 0.602\] | 3.83 | 326 | 10.166 \[9.621, 10.741\] | ahead |
| Wikidata 268 MB | 11 | upigz | 6.042 \[6.007, 6.077\] | 6.66 | 62 |  |  |
| Wikidata 268 MB | 11 | gzippy | 3.080 \[3.031, 3.130\] | 8.09 | 464 | 1.961 \[1.901, 2.024\] | ahead |
| Wikidata 268 MB | 11 | rapidgzip | 2.739 \[2.693, 2.785\] | 7.04 | 482 | 2.206 \[2.125, 2.290\] | ahead |
| Wikidata 268 MB | 11 | rapidgzip-rust | 2.564 \[2.552, 2.575\] | 5.86 | 276 | 2.357 \[2.324, 2.390\] | ahead |
| Wikidata 268 MB | 11 | riptide | 2.017 \[1.987, 2.047\] | 7.55 | 671 | 2.996 \[2.904, 3.090\] | ahead |
| Wikidata 268 MB | 11 | gzfast marker-path | 0.574 \[0.563, 0.585\] | 3.85 | 356 | 10.526 \[10.124, 10.945\] | ahead |
| Wikidata 268 MB | 12 | upigz | 6.041 \[5.976, 6.107\] | 7.14 | 66 |  |  |
| Wikidata 268 MB | 12 | gzippy | 3.029 \[2.980, 3.079\] | 8.62 | 532 | 1.994 \[1.932, 2.059\] | ahead |
| Wikidata 268 MB | 12 | rapidgzip | 2.735 \[2.693, 2.778\] | 7.13 | 485 | 2.209 \[2.126, 2.294\] | ahead |
| Wikidata 268 MB | 12 | rapidgzip-rust | 2.563 \[2.550, 2.577\] | 5.87 | 281 | 2.357 \[2.287, 2.429\] | ahead |
| Wikidata 268 MB | 12 | riptide | 1.994 \[1.956, 2.033\] | 7.80 | 674 | 3.030 \[2.882, 3.185\] | ahead |
| Wikidata 268 MB | 12 | gzfast marker-path | 0.576 \[0.563, 0.589\] | 3.85 | 355 | 10.496 \[9.864, 11.168\] | ahead |
| Wikidata 268 MB | 13 | upigz | 6.145 \[6.116, 6.175\] | 7.56 | 69 |  |  |
| Wikidata 268 MB | 13 | gzippy | 3.368 \[3.344, 3.393\] | 9.98 | 390 | 1.825 \[1.788, 1.862\] | ahead |
| Wikidata 268 MB | 13 | rapidgzip | 2.824 \[2.803, 2.846\] | 8.35 | 494 | 2.176 \[2.130, 2.223\] | ahead |
| Wikidata 268 MB | 13 | rapidgzip-rust | 2.505 \[2.492, 2.518\] | 6.18 | 316 | 2.453 \[2.418, 2.489\] | ahead |
| Wikidata 268 MB | 13 | riptide | 2.011 \[1.980, 2.042\] | 8.10 | 671 | 3.056 \[2.948, 3.168\] | ahead |
| Wikidata 268 MB | 13 | gzfast marker-path | 0.573 \[0.564, 0.583\] | 3.85 | 352 | 10.723 \[10.353, 11.107\] | ahead |
| Wikidata 268 MB | 14 | upigz | 6.220 \[6.182, 6.258\] | 8.04 | 66 |  |  |
| Wikidata 268 MB | 14 | gzippy | 3.376 \[3.335, 3.419\] | 10.45 | 416 | 1.842 \[1.777, 1.910\] | ahead |
| Wikidata 268 MB | 14 | rapidgzip | 2.804 \[2.764, 2.846\] | 8.31 | 492 | 2.218 \[2.139, 2.300\] | ahead |
| Wikidata 268 MB | 14 | rapidgzip-rust | 2.516 \[2.503, 2.528\] | 6.23 | 316 | 2.472 \[2.437, 2.508\] | ahead |
| Wikidata 268 MB | 14 | riptide | 2.009 \[1.967, 2.052\] | 8.26 | 674 | 3.097 \[2.969, 3.230\] | ahead |
| Wikidata 268 MB | 14 | gzfast marker-path | 0.572 \[0.561, 0.584\] | 3.83 | 350 | 10.865 \[10.270, 11.495\] | ahead |
| Wikidata 268 MB | 15 | upigz | 6.296 \[6.243, 6.349\] | 8.50 | 70 |  |  |
| Wikidata 268 MB | 15 | gzippy | 3.396 \[3.359, 3.433\] | 11.06 | 430 | 1.854 \[1.794, 1.915\] | ahead |
| Wikidata 268 MB | 15 | rapidgzip | 2.769 \[2.743, 2.796\] | 8.28 | 491 | 2.273 \[2.204, 2.345\] | ahead |
| Wikidata 268 MB | 15 | rapidgzip-rust | 2.519 \[2.507, 2.532\] | 6.20 | 322 | 2.499 \[2.441, 2.558\] | ahead |
| Wikidata 268 MB | 15 | riptide | 1.995 \[1.954, 2.036\] | 8.46 | 658 | 3.156 \[2.996, 3.325\] | ahead |
| Wikidata 268 MB | 15 | gzfast marker-path | 0.572 \[0.563, 0.581\] | 3.85 | 351 | 11.006 \[10.689, 11.333\] | ahead |
| Wikidata 268 MB | 16 | upigz | 6.385 \[6.358, 6.413\] | 8.93 | 67 |  |  |
| Wikidata 268 MB | 16 | gzippy | 3.407 \[3.369, 3.445\] | 11.83 | 454 | 1.874 \[1.832, 1.917\] | ahead |
| Wikidata 268 MB | 16 | rapidgzip | 2.939 \[2.913, 2.965\] | 10.23 | 499 | 2.173 \[2.128, 2.218\] | ahead |
| Wikidata 268 MB | 16 | rapidgzip-rust | 2.505 \[2.490, 2.520\] | 6.23 | 318 | 2.549 \[2.517, 2.583\] | ahead |
| Wikidata 268 MB | 16 | riptide | 2.081 \[2.035, 2.127\] | 8.94 | 651 | 3.069 \[2.931, 3.213\] | ahead |
| Wikidata 268 MB | 16 | gzfast marker-path | 0.573 \[0.563, 0.583\] | 3.84 | 350 | 11.146 \[10.731, 11.578\] | ahead |
| Wikidata 268 MB | 17 | upigz | 6.411 \[6.378, 6.444\] | 9.30 | 68 |  |  |
| Wikidata 268 MB | 17 | gzippy | 3.473 \[3.437, 3.509\] | 12.46 | 474 | 1.846 \[1.800, 1.894\] | ahead |
| Wikidata 268 MB | 17 | rapidgzip | 2.928 \[2.905, 2.951\] | 10.29 | 500 | 2.190 \[2.141, 2.240\] | ahead |
| Wikidata 268 MB | 17 | rapidgzip-rust | 2.463 \[2.451, 2.474\] | 6.58 | 351 | 2.603 \[2.567, 2.640\] | ahead |
| Wikidata 268 MB | 17 | riptide | 2.068 \[2.020, 2.116\] | 9.12 | 656 | 3.101 \[2.926, 3.286\] | ahead |
| Wikidata 268 MB | 17 | gzfast marker-path | 0.577 \[0.568, 0.586\] | 3.85 | 351 | 11.112 \[10.697, 11.542\] | ahead |
| Wikidata 268 MB | 18 | upigz | 6.454 \[6.403, 6.506\] | 9.70 | 67 |  |  |
| Wikidata 268 MB | 18 | gzippy | 3.451 \[3.412, 3.490\] | 13.20 | 488 | 1.870 \[1.808, 1.935\] | ahead |
| Wikidata 268 MB | 18 | rapidgzip | 2.918 \[2.895, 2.941\] | 10.19 | 500 | 2.212 \[2.163, 2.262\] | ahead |
| Wikidata 268 MB | 18 | rapidgzip-rust | 2.463 \[2.452, 2.475\] | 6.58 | 356 | 2.620 \[2.573, 2.668\] | ahead |
| Wikidata 268 MB | 18 | riptide | 2.085 \[2.046, 2.126\] | 9.44 | 653 | 3.095 \[2.963, 3.232\] | ahead |
| Wikidata 268 MB | 18 | gzfast marker-path | 0.573 \[0.566, 0.581\] | 3.84 | 350 | 11.254 \[10.864, 11.658\] | ahead |
| Wikidata 268 MB | 19 | upigz | 6.519 \[6.477, 6.561\] | 10.06 | 67 |  |  |
| Wikidata 268 MB | 19 | gzippy | 3.495 \[3.462, 3.527\] | 13.86 | 489 | 1.865 \[1.826, 1.905\] | ahead |
| Wikidata 268 MB | 19 | rapidgzip | 2.931 \[2.908, 2.955\] | 10.21 | 500 | 2.224 \[2.172, 2.277\] | ahead |
| Wikidata 268 MB | 19 | rapidgzip-rust | 2.471 \[2.454, 2.487\] | 6.56 | 350 | 2.639 \[2.576, 2.703\] | ahead |
| Wikidata 268 MB | 19 | riptide | 2.083 \[2.042, 2.126\] | 9.64 | 678 | 3.129 \[2.997, 3.267\] | ahead |
| Wikidata 268 MB | 19 | gzfast marker-path | 0.567 \[0.558, 0.577\] | 3.80 | 357 | 11.494 \[11.059, 11.946\] | ahead |
| Wikidata 268 MB | 20 | upigz | 6.366 \[6.315, 6.418\] | 9.83 | 68 |  |  |
| Wikidata 268 MB | 20 | gzippy | 3.402 \[3.361, 3.445\] | 13.98 | 573 | 1.871 \[1.801, 1.944\] | ahead |
| Wikidata 268 MB | 20 | rapidgzip | 3.119 \[3.094, 3.144\] | 13.15 | 508 | 2.041 \[1.984, 2.100\] | ahead |
| Wikidata 268 MB | 20 | rapidgzip-rust | 2.472 \[2.457, 2.487\] | 6.58 | 354 | 2.576 \[2.518, 2.635\] | ahead |
| Wikidata 268 MB | 20 | riptide | 2.048 \[1.999, 2.099\] | 9.60 | 696 | 3.108 \[2.949, 3.276\] | ahead |
| Wikidata 268 MB | 20 | gzfast marker-path | 0.566 \[0.553, 0.579\] | 3.78 | 356 | 11.256 \[10.640, 11.908\] | ahead |
| Wikidata 1.34 GB | 1 | gzippy | 1.766 \[1.763, 1.769\] | 1.00 | 24 | 0.881 \[0.877, 0.885\] | behind |
| Wikidata 1.34 GB | 1 | ISA-L | 1.722 \[1.719, 1.726\] | 1.00 | 4 | 0.903 \[0.899, 0.908\] | behind |
| Wikidata 1.34 GB | 1 | upigz | 1.556 \[1.553, 1.559\] | 1.00 | 188 |  |  |
| Wikidata 1.34 GB | 1 | rapidgzip-rust | 1.551 \[1.548, 1.553\] | 1.00 | 9 | 1.003 \[0.999, 1.008\] | level |
| Wikidata 1.34 GB | 1 | rapidgzip | 1.482 \[1.479, 1.486\] | 1.00 | 79 | 1.050 \[1.045, 1.055\] | unresolved |
| Wikidata 1.34 GB | 1 | libdeflate | 1.315 \[1.311, 1.319\] | 1.00 | 1,467 | 1.183 \[1.176, 1.190\] | ahead |
| Wikidata 1.34 GB | 2 | upigz | 2.317 \[2.297, 2.338\] | 1.93 | 202 |  |  |
| Wikidata 1.34 GB | 2 | rapidgzip | 1.912 \[1.909, 1.915\] | 1.98 | 184 | 1.212 \[1.191, 1.234\] | ahead |
| Wikidata 1.34 GB | 2 | rapidgzip-rust | 1.794 \[1.786, 1.802\] | 2.11 | 91 | 1.292 \[1.261, 1.322\] | ahead |
| Wikidata 1.34 GB | 2 | gzippy | 1.763 \[1.761, 1.766\] | 1.00 | 24 | 1.314 \[1.289, 1.339\] | ahead |
| Wikidata 1.34 GB | 3 | upigz | 3.055 \[3.052, 3.059\] | 2.67 | 212 |  |  |
| Wikidata 1.34 GB | 3 | rapidgzip-rust | 2.343 \[2.335, 2.350\] | 3.18 | 132 | 1.304 \[1.294, 1.314\] | ahead |
| Wikidata 1.34 GB | 3 | rapidgzip | 1.950 \[1.944, 1.956\] | 2.93 | 269 | 1.567 \[1.558, 1.576\] | ahead |
| Wikidata 1.34 GB | 3 | gzippy | 1.769 \[1.766, 1.772\] | 1.00 | 24 | 1.727 \[1.720, 1.734\] | ahead |
| Wikidata 1.34 GB | 4 | upigz | 3.805 \[3.796, 3.815\] | 3.37 | 214 |  |  |
| Wikidata 1.34 GB | 4 | rapidgzip-rust | 2.827 \[2.817, 2.837\] | 4.27 | 178 | 1.346 \[1.337, 1.355\] | ahead |
| Wikidata 1.34 GB | 4 | rapidgzip | 2.186 \[2.181, 2.190\] | 3.84 | 350 | 1.741 \[1.729, 1.753\] | ahead |
| Wikidata 1.34 GB | 4 | gzippy | 1.765 \[1.762, 1.769\] | 1.00 | 24 | 2.156 \[2.145, 2.166\] | ahead |
| Wikidata 1.34 GB | 5 | upigz | 4.454 \[4.442, 4.465\] | 4.01 | 225 |  |  |
| Wikidata 1.34 GB | 5 | rapidgzip-rust | 3.167 \[3.158, 3.176\] | 5.35 | 221 | 1.406 \[1.392, 1.421\] | ahead |
| Wikidata 1.34 GB | 5 | rapidgzip | 2.497 \[2.491, 2.502\] | 4.72 | 439 | 1.784 \[1.772, 1.796\] | ahead |
| Wikidata 1.34 GB | 5 | gzippy | 1.767 \[1.763, 1.772\] | 1.00 | 24 | 2.520 \[2.499, 2.541\] | ahead |
| Wikidata 1.34 GB | 6 | upigz | 5.084 \[5.075, 5.092\] | 4.57 | 227 |  |  |
| Wikidata 1.34 GB | 6 | rapidgzip-rust | 3.247 \[3.242, 3.252\] | 6.38 | 258 | 1.566 \[1.558, 1.573\] | ahead |
| Wikidata 1.34 GB | 6 | gzippy | 2.849 \[2.829, 2.870\] | 5.51 | 516 | 1.784 \[1.761, 1.808\] | ahead |
| Wikidata 1.34 GB | 6 | rapidgzip | 2.845 \[2.836, 2.855\] | 5.53 | 516 | 1.787 \[1.773, 1.801\] | ahead |
| Wikidata 1.34 GB | 7 | upigz | 5.611 \[5.589, 5.633\] | 5.09 | 236 |  |  |
| Wikidata 1.34 GB | 7 | rapidgzip-rust | 3.225 \[3.220, 3.230\] | 7.15 | 306 | 1.740 \[1.723, 1.757\] | ahead |
| Wikidata 1.34 GB | 7 | gzippy | 3.177 \[3.155, 3.199\] | 6.33 | 684 | 1.766 \[1.734, 1.799\] | ahead |
| Wikidata 1.34 GB | 7 | rapidgzip | 3.156 \[3.140, 3.173\] | 6.29 | 635 | 1.778 \[1.752, 1.803\] | ahead |
| Wikidata 1.34 GB | 8 | upigz | 6.096 \[6.073, 6.118\] | 5.57 | 240 |  |  |
| Wikidata 1.34 GB | 8 | gzippy | 3.461 \[3.434, 3.487\] | 7.13 | 658 | 1.761 \[1.727, 1.796\] | ahead |
| Wikidata 1.34 GB | 8 | rapidgzip | 3.423 \[3.409, 3.438\] | 7.09 | 802 | 1.781 \[1.764, 1.797\] | ahead |
| Wikidata 1.34 GB | 8 | rapidgzip-rust | 3.195 \[3.189, 3.200\] | 7.52 | 351 | 1.908 \[1.893, 1.923\] | ahead |
| Wikidata 1.34 GB | 9 | upigz | 6.417 \[6.361, 6.475\] | 6.03 | 250 |  |  |
| Wikidata 1.34 GB | 9 | rapidgzip | 3.664 \[3.647, 3.682\] | 8.05 | 894 | 1.751 \[1.718, 1.785\] | ahead |
| Wikidata 1.34 GB | 9 | gzippy | 3.646 \[3.621, 3.672\] | 7.92 | 906 | 1.760 \[1.725, 1.795\] | ahead |
| Wikidata 1.34 GB | 9 | rapidgzip-rust | 3.175 \[3.170, 3.180\] | 7.75 | 386 | 2.021 \[1.985, 2.058\] | ahead |
| Wikidata 1.34 GB | 10 | upigz | 6.785 \[6.728, 6.843\] | 6.65 | 209 |  |  |
| Wikidata 1.34 GB | 10 | gzippy | 3.832 \[3.795, 3.868\] | 8.78 | 1,159 | 1.771 \[1.720, 1.823\] | ahead |
| Wikidata 1.34 GB | 10 | rapidgzip | 3.717 \[3.684, 3.750\] | 8.88 | 1,031 | 1.826 \[1.774, 1.879\] | ahead |
| Wikidata 1.34 GB | 10 | rapidgzip-rust | 3.150 \[3.146, 3.155\] | 7.82 | 427 | 2.154 \[2.115, 2.193\] | ahead |
| Wikidata 1.34 GB | 11 | upigz | 6.829 \[6.782, 6.876\] | 7.16 | 212 |  |  |
| Wikidata 1.34 GB | 11 | gzippy | 3.806 \[3.763, 3.850\] | 9.56 | 1,285 | 1.794 \[1.739, 1.850\] | ahead |
| Wikidata 1.34 GB | 11 | rapidgzip | 3.693 \[3.674, 3.712\] | 9.81 | 1,130 | 1.849 \[1.815, 1.884\] | ahead |
| Wikidata 1.34 GB | 11 | rapidgzip-rust | 3.135 \[3.129, 3.140\] | 8.00 | 459 | 2.179 \[2.144, 2.214\] | ahead |
| Wikidata 1.34 GB | 12 | upigz | 6.936 \[6.906, 6.967\] | 7.65 | 215 |  |  |
| Wikidata 1.34 GB | 12 | gzippy | 3.888 \[3.845, 3.931\] | 10.33 | 1,294 | 1.784 \[1.740, 1.830\] | ahead |
| Wikidata 1.34 GB | 12 | rapidgzip | 3.678 \[3.660, 3.696\] | 10.66 | 1,245 | 1.886 \[1.862, 1.910\] | ahead |
| Wikidata 1.34 GB | 12 | rapidgzip-rust | 3.122 \[3.116, 3.127\] | 8.02 | 491 | 2.222 \[2.197, 2.247\] | ahead |
| Wikidata 1.34 GB | 13 | upigz | 7.079 \[7.052, 7.106\] | 8.20 | 216 |  |  |
| Wikidata 1.34 GB | 13 | gzippy | 3.953 \[3.916, 3.991\] | 11.18 | 1,427 | 1.791 \[1.753, 1.829\] | ahead |
| Wikidata 1.34 GB | 13 | rapidgzip | 3.689 \[3.667, 3.710\] | 11.46 | 1,408 | 1.919 \[1.891, 1.948\] | ahead |
| Wikidata 1.34 GB | 13 | rapidgzip-rust | 3.113 \[3.107, 3.120\] | 8.03 | 524 | 2.274 \[2.251, 2.296\] | ahead |
| Wikidata 1.34 GB | 14 | upigz | 7.168 \[7.137, 7.200\] | 8.71 | 219 |  |  |
| Wikidata 1.34 GB | 14 | gzippy | 4.023 \[3.984, 4.062\] | 11.99 | 1,556 | 1.782 \[1.747, 1.818\] | ahead |
| Wikidata 1.34 GB | 14 | rapidgzip | 3.718 \[3.703, 3.733\] | 12.27 | 1,397 | 1.928 \[1.906, 1.949\] | ahead |
| Wikidata 1.34 GB | 14 | rapidgzip-rust | 3.104 \[3.098, 3.110\] | 8.03 | 558 | 2.309 \[2.289, 2.330\] | ahead |
| Wikidata 1.34 GB | 15 | upigz | 7.296 \[7.253, 7.339\] | 9.26 | 217 |  |  |
| Wikidata 1.34 GB | 15 | gzippy | 4.034 \[3.996, 4.072\] | 12.81 | 1,721 | 1.809 \[1.773, 1.845\] | ahead |
| Wikidata 1.34 GB | 15 | rapidgzip | 3.723 \[3.697, 3.750\] | 13.03 | 1,523 | 1.959 \[1.920, 2.000\] | ahead |
| Wikidata 1.34 GB | 15 | rapidgzip-rust | 3.095 \[3.092, 3.099\] | 8.03 | 602 | 2.357 \[2.327, 2.387\] | ahead |
| Wikidata 1.34 GB | 16 | upigz | 7.407 \[7.375, 7.439\] | 9.77 | 215 |  |  |
| Wikidata 1.34 GB | 16 | gzippy | 4.012 \[3.982, 4.042\] | 13.57 | 1,737 | 1.846 \[1.813, 1.880\] | ahead |
| Wikidata 1.34 GB | 16 | rapidgzip | 3.705 \[3.685, 3.726\] | 13.74 | 1,702 | 1.999 \[1.971, 2.027\] | ahead |
| Wikidata 1.34 GB | 16 | rapidgzip-rust | 3.084 \[3.078, 3.091\] | 8.07 | 643 | 2.402 \[2.380, 2.423\] | ahead |
| Wikidata 1.34 GB | 17 | upigz | 7.485 \[7.459, 7.510\] | 10.24 | 219 |  |  |
| Wikidata 1.34 GB | 17 | gzippy | 4.015 \[3.964, 4.068\] | 14.40 | 1,587 | 1.864 \[1.816, 1.913\] | ahead |
| Wikidata 1.34 GB | 17 | rapidgzip | 3.737 \[3.724, 3.750\] | 14.57 | 1,807 | 2.003 \[1.988, 2.017\] | ahead |
| Wikidata 1.34 GB | 17 | rapidgzip-rust | 3.075 \[3.068, 3.081\] | 8.09 | 666 | 2.434 \[2.412, 2.456\] | ahead |
| Wikidata 1.34 GB | 18 | upigz | 7.599 \[7.567, 7.632\] | 10.73 | 216 |  |  |
| Wikidata 1.34 GB | 18 | gzippy | 3.990 \[3.940, 4.041\] | 15.20 | 1,593 | 1.905 \[1.845, 1.966\] | ahead |
| Wikidata 1.34 GB | 18 | rapidgzip | 3.747 \[3.729, 3.765\] | 15.43 | 1,947 | 2.028 \[2.001, 2.055\] | ahead |
| Wikidata 1.34 GB | 18 | rapidgzip-rust | 3.060 \[3.053, 3.066\] | 8.15 | 720 | 2.484 \[2.461, 2.507\] | ahead |
| Wikidata 1.34 GB | 19 | upigz | 7.633 \[7.606, 7.659\] | 11.13 | 217 |  |  |
| Wikidata 1.34 GB | 19 | gzippy | 3.968 \[3.930, 4.007\] | 15.94 | 1,552 | 1.923 \[1.879, 1.969\] | ahead |
| Wikidata 1.34 GB | 19 | rapidgzip | 3.749 \[3.737, 3.760\] | 16.44 | 2,112 | 2.036 \[2.012, 2.060\] | ahead |
| Wikidata 1.34 GB | 19 | rapidgzip-rust | 3.090 \[3.084, 3.095\] | 8.36 | 665 | 2.470 \[2.453, 2.488\] | ahead |
| Wikidata 1.34 GB | 20 | upigz | 7.388 \[7.353, 7.423\] | 10.72 | 218 |  |  |
| Wikidata 1.34 GB | 20 | gzippy | 3.982 \[3.941, 4.024\] | 16.89 | 1,617 | 1.855 \[1.818, 1.893\] | ahead |
| Wikidata 1.34 GB | 20 | rapidgzip | 3.770 \[3.756, 3.785\] | 17.32 | 2,174 | 1.959 \[1.931, 1.988\] | ahead |
| Wikidata 1.34 GB | 20 | rapidgzip-rust | 3.077 \[3.072, 3.082\] | 8.30 | 737 | 2.401 \[2.379, 2.423\] | ahead |
| Silesia 212 MB | 1 | ISA-L | 1.109 \[1.101, 1.116\] | 1.00 | 4 | 0.822 \[0.804, 0.839\] | behind |
| Silesia 212 MB | 1 | gzippy | 1.093 \[1.084, 1.102\] | 1.00 | 23 | 0.833 \[0.813, 0.854\] | behind |
| Silesia 212 MB | 1 | rapidgzip | 0.971 \[0.965, 0.978\] | 1.00 | 55 | 0.938 \[0.919, 0.957\] | behind |
| Silesia 212 MB | 1 | rapidgzip-rust | 0.947 \[0.942, 0.953\] | 1.00 | 9 | 0.962 \[0.945, 0.979\] | unresolved |
| Silesia 212 MB | 1 | upigz | 0.911 \[0.906, 0.915\] | 1.00 | 67 |  |  |
| Silesia 212 MB | 1 | libdeflate | 0.883 \[0.879, 0.888\] | 1.00 | 268 | 1.031 \[1.017, 1.045\] | level |
| Silesia 212 MB | 1 | rust-djinn | 0.628 \[0.625, 0.631\] | 1.00 | 270 | 1.450 \[1.430, 1.470\] | ahead |
| Silesia 212 MB | 1 | riptide | 0.584 \[0.582, 0.587\] | 1.90 | 377 | 1.558 \[1.538, 1.579\] | ahead |
| Silesia 212 MB | 1 | gzfast | 0.490 \[0.489, 0.492\] | 1.00 | 12 | 1.857 \[1.831, 1.884\] | ahead |
| Silesia 212 MB | 1 | gzfast marker-path | 0.490 \[0.489, 0.491\] | 1.00 | 12 | 1.859 \[1.840, 1.878\] | ahead |
| Silesia 212 MB | 1 | pigz helpers | 0.468 \[0.467, 0.468\] | 1.17 | 2 | 1.947 \[1.924, 1.970\] | ahead |
| Silesia 212 MB | 1 | GNU gzip | 0.463 \[0.462, 0.464\] | 1.00 | 2 | 1.969 \[1.952, 1.986\] | ahead |
| Silesia 212 MB | 1 | pigz | 0.459 \[0.457, 0.460\] | 1.00 | 2 | 1.986 \[1.962, 2.010\] | ahead |
| Silesia 212 MB | 2 | rapidgzip | 1.384 \[1.374, 1.393\] | 1.94 | 89 | 0.829 \[0.809, 0.850\] | behind |
| Silesia 212 MB | 2 | upigz | 1.147 \[1.139, 1.155\] | 1.92 | 86 |  |  |
| Silesia 212 MB | 2 | rapidgzip-rust | 1.093 \[1.088, 1.099\] | 1.97 | 91 | 1.049 \[1.031, 1.067\] | unresolved |
| Silesia 212 MB | 2 | gzippy | 1.088 \[1.083, 1.094\] | 1.00 | 23 | 1.054 \[1.030, 1.078\] | ahead |
| Silesia 212 MB | 2 | riptide | 0.799 \[0.797, 0.802\] | 2.68 | 405 | 1.435 \[1.408, 1.462\] | ahead |
| Silesia 212 MB | 2 | gzfast marker-path | 0.190 \[0.189, 0.190\] | 1.61 | 183 | 6.049 \[5.944, 6.155\] | ahead |
| Silesia 212 MB | 3 | rapidgzip | 1.762 \[1.757, 1.768\] | 2.80 | 116 | 0.840 \[0.833, 0.846\] | behind |
| Silesia 212 MB | 3 | rapidgzip-rust | 1.508 \[1.502, 1.513\] | 2.87 | 113 | 0.981 \[0.974, 0.989\] | level |
| Silesia 212 MB | 3 | upigz | 1.479 \[1.476, 1.482\] | 2.58 | 99 |  |  |
| Silesia 212 MB | 3 | gzippy | 1.357 \[1.353, 1.361\] | 2.81 | 122 | 1.090 \[1.083, 1.098\] | ahead |
| Silesia 212 MB | 3 | riptide | 0.972 \[0.970, 0.973\] | 3.32 | 396 | 1.523 \[1.516, 1.530\] | ahead |
| Silesia 212 MB | 3 | gzfast marker-path | 0.234 \[0.233, 0.234\] | 2.06 | 209 | 6.332 \[6.293, 6.371\] | ahead |
| Silesia 212 MB | 4 | rapidgzip | 2.104 \[2.099, 2.108\] | 3.61 | 134 | 0.862 \[0.857, 0.868\] | behind |
| Silesia 212 MB | 4 | upigz | 1.814 \[1.810, 1.818\] | 3.19 | 102 |  |  |
| Silesia 212 MB | 4 | rapidgzip-rust | 1.801 \[1.792, 1.810\] | 3.60 | 133 | 1.007 \[0.993, 1.022\] | level |
| Silesia 212 MB | 4 | gzippy | 1.773 \[1.767, 1.779\] | 3.72 | 134 | 1.023 \[1.013, 1.034\] | level |
| Silesia 212 MB | 4 | riptide | 1.085 \[1.082, 1.088\] | 3.75 | 415 | 1.671 \[1.660, 1.683\] | ahead |
| Silesia 212 MB | 4 | gzfast marker-path | 0.253 \[0.252, 0.254\] | 2.27 | 222 | 7.173 \[7.123, 7.224\] | ahead |
| Silesia 212 MB | 5 | rapidgzip | 2.305 \[2.296, 2.315\] | 4.26 | 162 | 0.903 \[0.892, 0.913\] | behind |
| Silesia 212 MB | 5 | upigz | 2.081 \[2.072, 2.089\] | 3.72 | 113 |  |  |
| Silesia 212 MB | 5 | rapidgzip-rust | 2.033 \[2.018, 2.048\] | 4.25 | 159 | 1.024 \[1.008, 1.039\] | level |
| Silesia 212 MB | 5 | gzippy | 2.011 \[1.999, 2.023\] | 4.34 | 172 | 1.035 \[1.017, 1.053\] | unresolved |
| Silesia 212 MB | 5 | riptide | 1.333 \[1.329, 1.336\] | 4.64 | 403 | 1.561 \[1.544, 1.579\] | ahead |
| Silesia 212 MB | 5 | gzfast marker-path | 0.269 \[0.268, 0.270\] | 2.47 | 263 | 7.740 \[7.653, 7.827\] | ahead |
| Silesia 212 MB | 6 | rapidgzip | 2.550 \[2.540, 2.560\] | 4.68 | 180 | 0.916 \[0.908, 0.925\] | behind |
| Silesia 212 MB | 6 | upigz | 2.337 \[2.331, 2.343\] | 4.19 | 116 |  |  |
| Silesia 212 MB | 6 | gzippy | 2.168 \[2.162, 2.174\] | 4.76 | 195 | 1.078 \[1.068, 1.088\] | ahead |
| Silesia 212 MB | 6 | rapidgzip-rust | 2.160 \[2.139, 2.182\] | 4.71 | 182 | 1.082 \[1.058, 1.105\] | ahead |
| Silesia 212 MB | 6 | riptide | 1.451 \[1.441, 1.461\] | 5.11 | 421 | 1.610 \[1.580, 1.641\] | ahead |
| Silesia 212 MB | 6 | gzfast marker-path | 0.285 \[0.284, 0.286\] | 2.64 | 301 | 8.201 \[8.142, 8.259\] | ahead |
| Silesia 212 MB | 7 | rapidgzip | 2.722 \[2.710, 2.733\] | 5.04 | 187 | 0.932 \[0.921, 0.942\] | behind |
| Silesia 212 MB | 7 | upigz | 2.535 \[2.529, 2.541\] | 4.59 | 123 |  |  |
| Silesia 212 MB | 7 | rapidgzip-rust | 2.266 \[2.245, 2.287\] | 5.24 | 190 | 1.119 \[1.096, 1.142\] | ahead |
| Silesia 212 MB | 7 | gzippy | 2.256 \[2.245, 2.267\] | 5.03 | 200 | 1.124 \[1.111, 1.137\] | ahead |
| Silesia 212 MB | 7 | riptide | 1.624 \[1.620, 1.627\] | 5.76 | 416 | 1.561 \[1.550, 1.572\] | ahead |
| Silesia 212 MB | 7 | gzfast marker-path | 0.291 \[0.290, 0.293\] | 2.72 | 325 | 8.707 \[8.609, 8.806\] | ahead |
| Silesia 212 MB | 8 | rapidgzip | 3.045 \[3.032, 3.058\] | 5.92 | 206 | 0.895 \[0.883, 0.906\] | behind |
| Silesia 212 MB | 8 | upigz | 2.724 \[2.713, 2.735\] | 4.97 | 130 |  |  |
| Silesia 212 MB | 8 | gzippy | 2.566 \[2.554, 2.578\] | 5.79 | 234 | 1.062 \[1.045, 1.079\] | ahead |
| Silesia 212 MB | 8 | rapidgzip-rust | 2.302 \[2.284, 2.321\] | 5.61 | 211 | 1.183 \[1.163, 1.204\] | ahead |
| Silesia 212 MB | 8 | riptide | 1.753 \[1.747, 1.759\] | 6.33 | 417 | 1.554 \[1.531, 1.578\] | ahead |
| Silesia 212 MB | 8 | gzfast marker-path | 0.306 \[0.304, 0.308\] | 2.89 | 340 | 8.901 \[8.759, 9.045\] | ahead |
| Silesia 212 MB | 9 | upigz | 2.898 \[2.886, 2.910\] | 5.34 | 135 |  |  |
| Silesia 212 MB | 9 | rapidgzip | 2.889 \[2.859, 2.919\] | 5.86 | 233 | 1.003 \[0.983, 1.024\] | level |
| Silesia 212 MB | 9 | gzippy | 2.724 \[2.701, 2.746\] | 6.98 | 279 | 1.064 \[1.040, 1.088\] | ahead |
| Silesia 212 MB | 9 | rapidgzip-rust | 2.310 \[2.295, 2.325\] | 5.98 | 226 | 1.254 \[1.233, 1.277\] | ahead |
| Silesia 212 MB | 9 | riptide | 1.766 \[1.757, 1.775\] | 6.55 | 431 | 1.641 \[1.623, 1.659\] | ahead |
| Silesia 212 MB | 9 | gzfast marker-path | 0.307 \[0.304, 0.309\] | 2.91 | 346 | 9.454 \[9.245, 9.668\] | ahead |
| Silesia 212 MB | 10 | rapidgzip | 2.945 \[2.906, 2.983\] | 6.10 | 246 | 0.948 \[0.916, 0.981\] | behind |
| Silesia 212 MB | 10 | gzippy | 2.885 \[2.857, 2.914\] | 7.58 | 263 | 0.967 \[0.943, 0.992\] | unresolved |
| Silesia 212 MB | 10 | upigz | 2.792 \[2.770, 2.813\] | 6.45 | 94 |  |  |
| Silesia 212 MB | 10 | rapidgzip-rust | 2.303 \[2.284, 2.321\] | 6.22 | 243 | 1.212 \[1.181, 1.244\] | ahead |
| Silesia 212 MB | 10 | riptide | 1.835 \[1.823, 1.848\] | 7.13 | 444 | 1.521 \[1.486, 1.558\] | ahead |
| Silesia 212 MB | 10 | gzfast marker-path | 0.298 \[0.295, 0.302\] | 3.01 | 347 | 9.360 \[9.043, 9.688\] | ahead |
| Silesia 212 MB | 11 | rapidgzip | 2.990 \[2.951, 3.029\] | 6.46 | 254 | 0.933 \[0.904, 0.964\] | behind |
| Silesia 212 MB | 11 | gzippy | 2.895 \[2.860, 2.930\] | 8.05 | 354 | 0.964 \[0.933, 0.996\] | unresolved |
| Silesia 212 MB | 11 | upigz | 2.790 \[2.776, 2.804\] | 6.87 | 98 |  |  |
| Silesia 212 MB | 11 | rapidgzip-rust | 2.320 \[2.296, 2.345\] | 6.52 | 255 | 1.202 \[1.171, 1.235\] | ahead |
| Silesia 212 MB | 11 | riptide | 1.884 \[1.859, 1.910\] | 7.63 | 428 | 1.481 \[1.444, 1.518\] | ahead |
| Silesia 212 MB | 11 | gzfast marker-path | 0.290 \[0.288, 0.292\] | 3.06 | 367 | 9.625 \[9.422, 9.832\] | ahead |
| Silesia 212 MB | 12 | rapidgzip | 2.979 \[2.936, 3.022\] | 6.73 | 262 | 0.941 \[0.907, 0.976\] | behind |
| Silesia 212 MB | 12 | gzippy | 2.908 \[2.879, 2.937\] | 8.65 | 351 | 0.964 \[0.941, 0.988\] | unresolved |
| Silesia 212 MB | 12 | upigz | 2.803 \[2.793, 2.813\] | 7.32 | 100 |  |  |
| Silesia 212 MB | 12 | rapidgzip-rust | 2.339 \[2.321, 2.357\] | 6.79 | 267 | 1.198 \[1.179, 1.218\] | ahead |
| Silesia 212 MB | 12 | riptide | 1.902 \[1.878, 1.927\] | 8.10 | 446 | 1.473 \[1.427, 1.521\] | ahead |
| Silesia 212 MB | 12 | gzfast marker-path | 0.290 \[0.287, 0.293\] | 3.05 | 363 | 9.661 \[9.399, 9.930\] | ahead |
| Silesia 212 MB | 13 | rapidgzip | 2.941 \[2.893, 2.989\] | 7.15 | 275 | 0.959 \[0.931, 0.988\] | unresolved |
| Silesia 212 MB | 13 | gzippy | 2.901 \[2.871, 2.932\] | 9.06 | 351 | 0.972 \[0.952, 0.993\] | unresolved |
| Silesia 212 MB | 13 | upigz | 2.821 \[2.808, 2.833\] | 7.80 | 100 |  |  |
| Silesia 212 MB | 13 | rapidgzip-rust | 2.307 \[2.286, 2.329\] | 6.91 | 277 | 1.223 \[1.193, 1.252\] | ahead |
| Silesia 212 MB | 13 | riptide | 1.881 \[1.848, 1.915\] | 8.38 | 452 | 1.500 \[1.439, 1.563\] | ahead |
| Silesia 212 MB | 13 | gzfast marker-path | 0.291 \[0.288, 0.294\] | 3.06 | 362 | 9.690 \[9.485, 9.899\] | ahead |
| Silesia 212 MB | 14 | rapidgzip | 2.979 \[2.920, 3.040\] | 7.64 | 282 | 0.959 \[0.917, 1.002\] | unresolved |
| Silesia 212 MB | 14 | gzippy | 2.910 \[2.890, 2.931\] | 9.67 | 355 | 0.981 \[0.968, 0.995\] | level |
| Silesia 212 MB | 14 | upigz | 2.856 \[2.844, 2.868\] | 8.25 | 101 |  |  |
| Silesia 212 MB | 14 | rapidgzip-rust | 2.311 \[2.295, 2.327\] | 7.01 | 297 | 1.236 \[1.214, 1.258\] | ahead |
| Silesia 212 MB | 14 | riptide | 1.980 \[1.955, 2.005\] | 9.25 | 446 | 1.443 \[1.404, 1.482\] | ahead |
| Silesia 212 MB | 14 | gzfast marker-path | 0.292 \[0.289, 0.295\] | 3.07 | 366 | 9.777 \[9.564, 9.994\] | ahead |
| Silesia 212 MB | 15 | gzippy | 2.900 \[2.877, 2.924\] | 10.54 | 362 | 0.992 \[0.974, 1.011\] | level |
| Silesia 212 MB | 15 | upigz | 2.878 \[2.863, 2.893\] | 8.66 | 102 |  |  |
| Silesia 212 MB | 15 | rapidgzip | 2.815 \[2.763, 2.869\] | 7.57 | 291 | 1.022 \[0.980, 1.066\] | unresolved |
| Silesia 212 MB | 15 | rapidgzip-rust | 2.286 \[2.269, 2.303\] | 7.05 | 317 | 1.259 \[1.232, 1.287\] | ahead |
| Silesia 212 MB | 15 | riptide | 2.060 \[2.039, 2.081\] | 10.05 | 444 | 1.397 \[1.363, 1.431\] | ahead |
| Silesia 212 MB | 15 | gzfast marker-path | 0.293 \[0.289, 0.296\] | 3.06 | 367 | 9.836 \[9.510, 10.172\] | ahead |
| Silesia 212 MB | 16 | upigz | 2.918 \[2.905, 2.930\] | 9.07 | 103 |  |  |
| Silesia 212 MB | 16 | gzippy | 2.909 \[2.880, 2.938\] | 11.03 | 368 | 1.003 \[0.975, 1.032\] | level |
| Silesia 212 MB | 16 | rapidgzip | 2.813 \[2.768, 2.859\] | 7.86 | 292 | 1.037 \[0.998, 1.078\] | unresolved |
| Silesia 212 MB | 16 | rapidgzip-rust | 2.293 \[2.275, 2.311\] | 7.17 | 324 | 1.272 \[1.244, 1.301\] | ahead |
| Silesia 212 MB | 16 | riptide | 2.057 \[2.043, 2.072\] | 10.32 | 444 | 1.418 \[1.398, 1.438\] | ahead |
| Silesia 212 MB | 16 | gzfast marker-path | 0.292 \[0.289, 0.296\] | 3.06 | 368 | 9.980 \[9.690, 10.280\] | ahead |
| Silesia 212 MB | 17 | upigz | 2.939 \[2.922, 2.956\] | 9.45 | 103 |  |  |
| Silesia 212 MB | 17 | gzippy | 2.929 \[2.895, 2.963\] | 11.57 | 376 | 1.003 \[0.971, 1.037\] | level |
| Silesia 212 MB | 17 | rapidgzip | 2.767 \[2.718, 2.818\] | 7.86 | 294 | 1.062 \[1.021, 1.104\] | ahead |
| Silesia 212 MB | 17 | rapidgzip-rust | 2.363 \[2.350, 2.377\] | 6.28 | 234 | 1.243 \[1.223, 1.264\] | ahead |
| Silesia 212 MB | 17 | riptide | 2.045 \[2.027, 2.063\] | 10.43 | 450 | 1.437 \[1.411, 1.464\] | ahead |
| Silesia 212 MB | 17 | gzfast marker-path | 0.291 \[0.288, 0.293\] | 3.07 | 362 | 10.108 \[9.923, 10.296\] | ahead |
| Silesia 212 MB | 18 | gzippy | 3.002 \[2.967, 3.037\] | 12.26 | 366 | 0.993 \[0.968, 1.019\] | level |
| Silesia 212 MB | 18 | upigz | 2.982 \[2.970, 2.994\] | 9.90 | 104 |  |  |
| Silesia 212 MB | 18 | rapidgzip | 2.751 \[2.711, 2.791\] | 7.84 | 294 | 1.084 \[1.048, 1.121\] | ahead |
| Silesia 212 MB | 18 | rapidgzip-rust | 2.378 \[2.361, 2.394\] | 6.28 | 229 | 1.254 \[1.230, 1.279\] | ahead |
| Silesia 212 MB | 18 | riptide | 2.050 \[2.036, 2.064\] | 10.61 | 449 | 1.454 \[1.431, 1.479\] | ahead |
| Silesia 212 MB | 18 | gzfast marker-path | 0.290 \[0.286, 0.294\] | 3.05 | 362 | 10.284 \[9.983, 10.594\] | ahead |
| Silesia 212 MB | 19 | rapidgzip | 3.018 \[2.985, 3.052\] | 9.09 | 295 | 0.991 \[0.969, 1.014\] | level |
| Silesia 212 MB | 19 | upigz | 2.992 \[2.983, 3.001\] | 10.22 | 105 |  |  |
| Silesia 212 MB | 19 | gzippy | 2.991 \[2.960, 3.022\] | 12.55 | 370 | 1.000 \[0.980, 1.022\] | level |
| Silesia 212 MB | 19 | rapidgzip-rust | 2.369 \[2.352, 2.386\] | 6.26 | 231 | 1.263 \[1.245, 1.282\] | ahead |
| Silesia 212 MB | 19 | riptide | 2.035 \[2.013, 2.056\] | 10.78 | 465 | 1.470 \[1.440, 1.502\] | ahead |
| Silesia 212 MB | 19 | gzfast marker-path | 0.289 \[0.286, 0.293\] | 3.05 | 367 | 10.335 \[10.122, 10.552\] | ahead |
| Silesia 212 MB | 20 | gzippy | 3.054 \[3.012, 3.097\] | 13.11 | 386 | 0.971 \[0.940, 1.003\] | unresolved |
| Silesia 212 MB | 20 | rapidgzip | 3.017 \[2.986, 3.049\] | 9.10 | 295 | 0.983 \[0.960, 1.006\] | level |
| Silesia 212 MB | 20 | upigz | 2.965 \[2.954, 2.975\] | 10.19 | 106 |  |  |
| Silesia 212 MB | 20 | rapidgzip-rust | 2.373 \[2.357, 2.388\] | 6.25 | 229 | 1.250 \[1.231, 1.269\] | ahead |
| Silesia 212 MB | 20 | riptide | 2.047 \[2.032, 2.061\] | 10.85 | 479 | 1.449 \[1.424, 1.474\] | ahead |
| Silesia 212 MB | 20 | gzfast marker-path | 0.291 \[0.289, 0.293\] | 3.07 | 362 | 10.190 \[10.021, 10.363\] | ahead |

upigz against its own duplicate: Wikidata 268 MB 1.006 \[0.988, 1.025\]; Wikidata 1.34 GB 1.008 \[0.997, 1.019\]; Silesia 212 MB 1.002 \[0.993, 1.011\].

#### Fresh whole output

| File | Workers | Decoder | GB/s \[95%\] | CPUs | Peak MiB | upigz over it | Verdict on upigz |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Wikidata 268 MB | 1 | libdeflate | 1.434 \[1.419, 1.449\] | 1.00 | 296 | 0.833 \[0.810, 0.857\] | behind |
| Wikidata 268 MB | 1 | gzippy | 1.216 \[1.208, 1.223\] | 1.00 | 302 | 0.983 \[0.966, 1.000\] | level |
| Wikidata 268 MB | 1 | ISA-L | 1.198 \[1.184, 1.212\] | 1.00 | 296 | 0.997 \[0.972, 1.023\] | level |
| Wikidata 268 MB | 1 | upigz | 1.195 \[1.187, 1.202\] | 1.00 | 296 |  |  |
| Wikidata 268 MB | 1 | zlib-rs | 1.105 \[1.097, 1.114\] | 1.00 | 296 | 1.081 \[1.061, 1.101\] | ahead |
| Wikidata 268 MB | 1 | zlib-ng | 1.090 \[1.083, 1.097\] | 1.00 | 296 | 1.096 \[1.077, 1.115\] | ahead |
| Wikidata 268 MB | 1 | rapidgzip-rust | 1.085 \[1.078, 1.093\] | 1.00 | 302 | 1.101 \[1.076, 1.126\] | ahead |
| Wikidata 268 MB | 1 | rapidgzip | 0.972 \[0.968, 0.977\] | 1.00 | 364 | 1.228 \[1.204, 1.253\] | ahead |
| Wikidata 268 MB | 1 | rust-djinn | 0.854 \[0.846, 0.862\] | 1.00 | 296 | 1.399 \[1.363, 1.436\] | ahead |
| Wikidata 268 MB | 1 | zune-inflate | 0.733 \[0.730, 0.735\] | 1.00 | 296 | 1.631 \[1.614, 1.648\] | ahead |
| Wikidata 268 MB | 2 | upigz | 1.886 \[1.869, 1.903\] | 1.97 | 302 |  |  |
| Wikidata 268 MB | 2 | rapidgzip | 1.480 \[1.470, 1.490\] | 1.96 | 413 | 1.274 \[1.248, 1.301\] | ahead |
| Wikidata 268 MB | 2 | rapidgzip-rust | 1.448 \[1.438, 1.457\] | 2.38 | 379 | 1.302 \[1.272, 1.334\] | ahead |
| Wikidata 268 MB | 2 | gzippy | 1.216 \[1.208, 1.223\] | 1.00 | 302 | 1.551 \[1.521, 1.582\] | ahead |
| Wikidata 268 MB | 3 | upigz | 2.728 \[2.712, 2.744\] | 2.92 | 305 |  |  |
| Wikidata 268 MB | 3 | rapidgzip-rust | 1.859 \[1.853, 1.865\] | 3.39 | 401 | 1.468 \[1.444, 1.492\] | ahead |
| Wikidata 268 MB | 3 | rapidgzip | 1.729 \[1.723, 1.734\] | 2.81 | 453 | 1.578 \[1.558, 1.599\] | ahead |
| Wikidata 268 MB | 3 | gzippy | 1.213 \[1.205, 1.222\] | 1.00 | 302 | 2.249 \[2.203, 2.295\] | ahead |
| Wikidata 268 MB | 4 | upigz | 3.514 \[3.495, 3.534\] | 3.82 | 307 |  |  |
| Wikidata 268 MB | 4 | rapidgzip-rust | 1.841 \[1.834, 1.849\] | 3.54 | 447 | 1.908 \[1.880, 1.937\] | ahead |
| Wikidata 268 MB | 4 | rapidgzip | 1.688 \[1.651, 1.726\] | 3.45 | 538 | 2.082 \[1.983, 2.186\] | ahead |
| Wikidata 268 MB | 4 | gzippy | 1.216 \[1.209, 1.223\] | 1.00 | 302 | 2.890 \[2.842, 2.939\] | ahead |
| Wikidata 268 MB | 5 | upigz | 4.220 \[4.179, 4.261\] | 4.68 | 309 |  |  |
| Wikidata 268 MB | 5 | rapidgzip-rust | 1.832 \[1.819, 1.845\] | 3.63 | 475 | 2.303 \[2.243, 2.366\] | ahead |
| Wikidata 268 MB | 5 | rapidgzip | 1.719 \[1.708, 1.730\] | 3.95 | 652 | 2.455 \[2.401, 2.510\] | ahead |
| Wikidata 268 MB | 5 | gzippy | 1.214 \[1.205, 1.223\] | 1.00 | 302 | 3.476 \[3.375, 3.580\] | ahead |
| Wikidata 268 MB | 6 | upigz | 5.019 \[4.995, 5.044\] | 5.60 | 311 |  |  |
| Wikidata 268 MB | 6 | rapidgzip-rust | 1.828 \[1.816, 1.840\] | 3.64 | 491 | 2.747 \[2.689, 2.805\] | ahead |
| Wikidata 268 MB | 6 | gzippy | 1.825 \[1.808, 1.842\] | 4.70 | 694 | 2.751 \[2.698, 2.804\] | ahead |
| Wikidata 268 MB | 6 | rapidgzip | 1.805 \[1.794, 1.816\] | 4.23 | 695 | 2.781 \[2.743, 2.820\] | ahead |
| Wikidata 268 MB | 7 | upigz | 5.581 \[5.535, 5.627\] | 6.26 | 313 |  |  |
| Wikidata 268 MB | 7 | gzippy | 1.842 \[1.818, 1.867\] | 4.92 | 668 | 3.029 \[2.929, 3.133\] | ahead |
| Wikidata 268 MB | 7 | rapidgzip-rust | 1.821 \[1.813, 1.829\] | 3.72 | 497 | 3.064 \[2.997, 3.133\] | ahead |
| Wikidata 268 MB | 7 | rapidgzip | 1.771 \[1.764, 1.778\] | 4.36 | 721 | 3.151 \[3.085, 3.219\] | ahead |
| Wikidata 268 MB | 8 | upigz | 6.217 \[6.063, 6.374\] | 7.15 | 315 |  |  |
| Wikidata 268 MB | 8 | gzippy | 1.987 \[1.973, 2.000\] | 5.59 | 695 | 3.129 \[2.965, 3.302\] | ahead |
| Wikidata 268 MB | 8 | rapidgzip | 1.826 \[1.820, 1.832\] | 4.73 | 738 | 3.405 \[3.236, 3.584\] | ahead |
| Wikidata 268 MB | 8 | rapidgzip-rust | 1.811 \[1.803, 1.818\] | 3.72 | 500 | 3.434 \[3.254, 3.623\] | ahead |
| Wikidata 268 MB | 9 | upigz | 6.795 \[6.642, 6.952\] | 7.88 | 316 |  |  |
| Wikidata 268 MB | 9 | gzippy | 2.012 \[1.957, 2.070\] | 5.75 | 735 | 3.377 \[3.124, 3.651\] | ahead |
| Wikidata 268 MB | 9 | rapidgzip-rust | 1.817 \[1.805, 1.828\] | 3.71 | 510 | 3.741 \[3.598, 3.889\] | ahead |
| Wikidata 268 MB | 9 | rapidgzip | 1.806 \[1.798, 1.813\] | 4.97 | 754 | 3.764 \[3.583, 3.953\] | ahead |
| Wikidata 268 MB | 10 | upigz | 7.605 \[7.441, 7.773\] | 9.24 | 304 |  |  |
| Wikidata 268 MB | 10 | gzippy | 1.915 \[1.868, 1.963\] | 5.75 | 789 | 3.971 \[3.739, 4.218\] | ahead |
| Wikidata 268 MB | 10 | rapidgzip | 1.794 \[1.777, 1.812\] | 5.04 | 783 | 4.239 \[4.038, 4.450\] | ahead |
| Wikidata 268 MB | 10 | rapidgzip-rust | 1.790 \[1.780, 1.800\] | 3.83 | 535 | 4.249 \[4.027, 4.483\] | ahead |
| Wikidata 268 MB | 11 | upigz | 7.528 \[7.386, 7.672\] | 9.84 | 305 |  |  |
| Wikidata 268 MB | 11 | gzippy | 1.898 \[1.868, 1.927\] | 6.04 | 794 | 3.967 \[3.798, 4.144\] | ahead |
| Wikidata 268 MB | 11 | rapidgzip | 1.848 \[1.809, 1.888\] | 5.48 | 779 | 4.073 \[3.811, 4.352\] | ahead |
| Wikidata 268 MB | 11 | rapidgzip-rust | 1.785 \[1.773, 1.797\] | 3.81 | 534 | 4.218 \[4.032, 4.412\] | ahead |
| Wikidata 268 MB | 12 | upigz | 7.754 \[7.628, 7.881\] | 10.73 | 305 |  |  |
| Wikidata 268 MB | 12 | gzippy | 1.898 \[1.854, 1.943\] | 6.31 | 821 | 4.086 \[3.911, 4.269\] | ahead |
| Wikidata 268 MB | 12 | rapidgzip | 1.825 \[1.799, 1.852\] | 5.44 | 779 | 4.247 \[4.065, 4.438\] | ahead |
| Wikidata 268 MB | 12 | rapidgzip-rust | 1.790 \[1.777, 1.802\] | 3.82 | 537 | 4.332 \[4.155, 4.517\] | ahead |
| Wikidata 268 MB | 13 | upigz | 7.888 \[7.815, 7.960\] | 11.55 | 306 |  |  |
| Wikidata 268 MB | 13 | gzippy | 1.962 \[1.920, 2.004\] | 6.94 | 775 | 4.021 \[3.822, 4.231\] | ahead |
| Wikidata 268 MB | 13 | rapidgzip | 1.821 \[1.806, 1.835\] | 6.20 | 787 | 4.332 \[4.252, 4.414\] | ahead |
| Wikidata 268 MB | 13 | rapidgzip-rust | 1.762 \[1.755, 1.769\] | 3.95 | 564 | 4.476 \[4.390, 4.565\] | ahead |
| Wikidata 268 MB | 14 | upigz | 8.170 \[8.116, 8.225\] | 12.56 | 307 |  |  |
| Wikidata 268 MB | 14 | gzippy | 1.937 \[1.905, 1.969\] | 7.24 | 781 | 4.218 \[4.081, 4.360\] | ahead |
| Wikidata 268 MB | 14 | rapidgzip | 1.833 \[1.804, 1.862\] | 6.24 | 788 | 4.457 \[4.283, 4.638\] | ahead |
| Wikidata 268 MB | 14 | rapidgzip-rust | 1.772 \[1.766, 1.778\] | 3.95 | 568 | 4.610 \[4.541, 4.679\] | ahead |
| Wikidata 268 MB | 15 | upigz | 8.267 \[8.208, 8.326\] | 13.25 | 308 |  |  |
| Wikidata 268 MB | 15 | gzippy | 1.933 \[1.917, 1.949\] | 7.59 | 800 | 4.277 \[4.178, 4.378\] | ahead |
| Wikidata 268 MB | 15 | rapidgzip | 1.835 \[1.806, 1.865\] | 6.23 | 785 | 4.504 \[4.341, 4.673\] | ahead |
| Wikidata 268 MB | 15 | rapidgzip-rust | 1.765 \[1.753, 1.777\] | 3.95 | 566 | 4.684 \[4.583, 4.787\] | ahead |
| Wikidata 268 MB | 16 | upigz | 8.283 \[8.162, 8.406\] | 13.99 | 308 |  |  |
| Wikidata 268 MB | 16 | gzippy | 1.912 \[1.892, 1.932\] | 7.80 | 808 | 4.333 \[4.189, 4.481\] | ahead |
| Wikidata 268 MB | 16 | rapidgzip | 1.839 \[1.804, 1.874\] | 7.17 | 792 | 4.505 \[4.318, 4.701\] | ahead |
| Wikidata 268 MB | 16 | rapidgzip-rust | 1.768 \[1.754, 1.781\] | 3.95 | 555 | 4.686 \[4.508, 4.871\] | ahead |
| Wikidata 268 MB | 17 | upigz | 8.727 \[8.675, 8.780\] | 15.34 | 309 |  |  |
| Wikidata 268 MB | 17 | gzippy | 1.929 \[1.909, 1.949\] | 8.31 | 820 | 4.525 \[4.425, 4.627\] | ahead |
| Wikidata 268 MB | 17 | rapidgzip | 1.833 \[1.805, 1.861\] | 7.25 | 794 | 4.762 \[4.606, 4.922\] | ahead |
| Wikidata 268 MB | 17 | rapidgzip-rust | 1.728 \[1.713, 1.743\] | 4.15 | 603 | 5.050 \[4.918, 5.185\] | ahead |
| Wikidata 268 MB | 18 | upigz | 8.692 \[8.622, 8.763\] | 15.90 | 310 |  |  |
| Wikidata 268 MB | 18 | gzippy | 1.932 \[1.910, 1.953\] | 8.73 | 808 | 4.500 \[4.355, 4.648\] | ahead |
| Wikidata 268 MB | 18 | rapidgzip | 1.808 \[1.784, 1.833\] | 7.18 | 792 | 4.807 \[4.643, 4.977\] | ahead |
| Wikidata 268 MB | 18 | rapidgzip-rust | 1.737 \[1.724, 1.750\] | 4.16 | 609 | 5.005 \[4.892, 5.120\] | ahead |
| Wikidata 268 MB | 19 | upigz | 8.860 \[8.799, 8.922\] | 16.59 | 310 |  |  |
| Wikidata 268 MB | 19 | gzippy | 1.933 \[1.920, 1.945\] | 9.16 | 815 | 4.585 \[4.505, 4.666\] | ahead |
| Wikidata 268 MB | 19 | rapidgzip | 1.810 \[1.796, 1.824\] | 7.30 | 792 | 4.894 \[4.790, 5.000\] | ahead |
| Wikidata 268 MB | 19 | rapidgzip-rust | 1.736 \[1.729, 1.742\] | 4.14 | 599 | 5.105 \[5.013, 5.198\] | ahead |
| Wikidata 268 MB | 20 | upigz | 9.031 \[8.928, 9.135\] | 17.32 | 311 |  |  |
| Wikidata 268 MB | 20 | gzippy | 1.892 \[1.868, 1.916\] | 8.95 | 830 | 4.774 \[4.577, 4.980\] | ahead |
| Wikidata 268 MB | 20 | rapidgzip | 1.863 \[1.847, 1.879\] | 8.56 | 801 | 4.848 \[4.709, 4.991\] | ahead |
| Wikidata 268 MB | 20 | rapidgzip-rust | 1.734 \[1.724, 1.745\] | 4.17 | 606 | 5.207 \[5.059, 5.358\] | ahead |
| Wikidata 1.34 GB | 1 | libdeflate | 1.487 \[1.485, 1.490\] | 1.00 | 1,467 | 0.840 \[0.836, 0.845\] | behind |
| Wikidata 1.34 GB | 1 | gzippy | 1.272 \[1.270, 1.274\] | 1.00 | 1,473 | 0.983 \[0.978, 0.987\] | level |
| Wikidata 1.34 GB | 1 | upigz | 1.250 \[1.248, 1.252\] | 1.00 | 1,468 |  |  |
| Wikidata 1.34 GB | 1 | ISA-L | 1.236 \[1.232, 1.241\] | 1.00 | 1,468 | 1.011 \[1.002, 1.020\] | level |
| Wikidata 1.34 GB | 1 | rapidgzip-rust | 1.132 \[1.128, 1.137\] | 1.00 | 1,473 | 1.104 \[1.095, 1.113\] | ahead |
| Wikidata 1.34 GB | 1 | rapidgzip | 1.046 \[1.044, 1.048\] | 1.00 | 1,544 | 1.195 \[1.189, 1.201\] | ahead |
| Wikidata 1.34 GB | 2 | upigz | 2.045 \[2.040, 2.050\] | 1.99 | 1,474 |  |  |
| Wikidata 1.34 GB | 2 | rapidgzip | 1.679 \[1.675, 1.684\] | 1.99 | 1,621 | 1.218 \[1.207, 1.229\] | ahead |
| Wikidata 1.34 GB | 2 | rapidgzip-rust | 1.646 \[1.642, 1.650\] | 2.52 | 1,552 | 1.243 \[1.234, 1.251\] | ahead |
| Wikidata 1.34 GB | 2 | gzippy | 1.271 \[1.269, 1.273\] | 1.00 | 1,473 | 1.609 \[1.597, 1.621\] | ahead |
| Wikidata 1.34 GB | 3 | upigz | 2.894 \[2.890, 2.898\] | 2.98 | 1,477 |  |  |
| Wikidata 1.34 GB | 3 | rapidgzip-rust | 2.117 \[2.108, 2.126\] | 3.65 | 1,581 | 1.367 \[1.356, 1.379\] | ahead |
| Wikidata 1.34 GB | 3 | rapidgzip | 1.997 \[1.988, 2.007\] | 2.95 | 1,681 | 1.449 \[1.434, 1.464\] | ahead |
| Wikidata 1.34 GB | 3 | gzippy | 1.273 \[1.270, 1.275\] | 1.00 | 1,473 | 2.274 \[2.261, 2.288\] | ahead |
| Wikidata 1.34 GB | 4 | upigz | 3.802 \[3.792, 3.811\] | 3.96 | 1,479 |  |  |
| Wikidata 1.34 GB | 4 | rapidgzip-rust | 2.117 \[2.108, 2.125\] | 3.84 | 1,611 | 1.796 \[1.779, 1.814\] | ahead |
| Wikidata 1.34 GB | 4 | rapidgzip | 1.982 \[1.967, 1.997\] | 3.85 | 1,754 | 1.918 \[1.892, 1.944\] | ahead |
| Wikidata 1.34 GB | 4 | gzippy | 1.271 \[1.270, 1.273\] | 1.00 | 1,473 | 2.990 \[2.976, 3.004\] | ahead |
| Wikidata 1.34 GB | 5 | upigz | 4.620 \[4.606, 4.634\] | 4.93 | 1,481 |  |  |
| Wikidata 1.34 GB | 5 | rapidgzip-rust | 2.119 \[2.114, 2.124\] | 3.88 | 1,642 | 2.180 \[2.163, 2.197\] | ahead |
| Wikidata 1.34 GB | 5 | rapidgzip | 2.100 \[2.091, 2.109\] | 4.62 | 1,871 | 2.200 \[2.177, 2.223\] | ahead |
| Wikidata 1.34 GB | 5 | gzippy | 1.273 \[1.270, 1.276\] | 1.00 | 1,473 | 3.629 \[3.597, 3.660\] | ahead |
| Wikidata 1.34 GB | 6 | upigz | 5.484 \[5.455, 5.513\] | 5.88 | 1,483 |  |  |
| Wikidata 1.34 GB | 6 | gzippy | 2.439 \[2.415, 2.464\] | 5.74 | 2,214 | 2.248 \[2.193, 2.304\] | ahead |
| Wikidata 1.34 GB | 6 | rapidgzip | 2.284 \[2.274, 2.295\] | 5.45 | 2,150 | 2.400 \[2.371, 2.430\] | ahead |
| Wikidata 1.34 GB | 6 | rapidgzip-rust | 2.102 \[2.091, 2.112\] | 3.87 | 1,678 | 2.609 \[2.568, 2.651\] | ahead |
| Wikidata 1.34 GB | 7 | upigz | 6.381 \[6.362, 6.400\] | 6.86 | 1,485 |  |  |
| Wikidata 1.34 GB | 7 | gzippy | 2.450 \[2.440, 2.461\] | 6.01 | 2,474 | 2.604 \[2.576, 2.633\] | ahead |
| Wikidata 1.34 GB | 7 | rapidgzip | 2.381 \[2.363, 2.399\] | 6.12 | 2,402 | 2.680 \[2.643, 2.717\] | ahead |
| Wikidata 1.34 GB | 7 | rapidgzip-rust | 2.105 \[2.099, 2.110\] | 3.90 | 1,722 | 3.032 \[3.006, 3.058\] | ahead |
| Wikidata 1.34 GB | 8 | upigz | 7.206 \[7.171, 7.242\] | 7.80 | 1,486 |  |  |
| Wikidata 1.34 GB | 8 | gzippy | 2.437 \[2.429, 2.445\] | 6.20 | 2,804 | 2.957 \[2.917, 2.998\] | ahead |
| Wikidata 1.34 GB | 8 | rapidgzip | 2.370 \[2.349, 2.391\] | 6.46 | 2,568 | 3.041 \[2.972, 3.110\] | ahead |
| Wikidata 1.34 GB | 8 | rapidgzip-rust | 2.098 \[2.091, 2.105\] | 3.91 | 1,727 | 3.435 \[3.394, 3.477\] | ahead |
| Wikidata 1.34 GB | 9 | upigz | 7.944 \[7.857, 8.032\] | 8.71 | 1,488 |  |  |
| Wikidata 1.34 GB | 9 | gzippy | 2.400 \[2.388, 2.413\] | 6.35 | 2,893 | 3.310 \[3.239, 3.382\] | ahead |
| Wikidata 1.34 GB | 9 | rapidgzip | 2.364 \[2.350, 2.378\] | 6.85 | 2,843 | 3.361 \[3.276, 3.447\] | ahead |
| Wikidata 1.34 GB | 9 | rapidgzip-rust | 2.091 \[2.087, 2.095\] | 3.96 | 1,770 | 3.799 \[3.718, 3.883\] | ahead |
| Wikidata 1.34 GB | 10 | upigz | 8.352 \[8.232, 8.474\] | 9.78 | 1,476 |  |  |
| Wikidata 1.34 GB | 10 | gzippy | 2.270 \[2.249, 2.291\] | 6.34 | 3,052 | 3.679 \[3.547, 3.816\] | ahead |
| Wikidata 1.34 GB | 10 | rapidgzip | 2.258 \[2.235, 2.282\] | 7.08 | 2,930 | 3.699 \[3.573, 3.830\] | ahead |
| Wikidata 1.34 GB | 10 | rapidgzip-rust | 2.027 \[2.007, 2.046\] | 4.01 | 1,814 | 4.121 \[3.956, 4.293\] | ahead |
| Wikidata 1.34 GB | 11 | upigz | 8.305 \[8.222, 8.389\] | 10.43 | 1,477 |  |  |
| Wikidata 1.34 GB | 11 | gzippy | 2.232 \[2.204, 2.260\] | 6.58 | 3,231 | 3.721 \[3.589, 3.858\] | ahead |
| Wikidata 1.34 GB | 11 | rapidgzip | 2.217 \[2.199, 2.234\] | 7.44 | 3,090 | 3.747 \[3.673, 3.822\] | ahead |
| Wikidata 1.34 GB | 11 | rapidgzip-rust | 2.022 \[2.008, 2.037\] | 4.08 | 1,849 | 4.107 \[3.998, 4.218\] | ahead |
| Wikidata 1.34 GB | 12 | upigz | 8.506 \[8.468, 8.544\] | 11.35 | 1,477 |  |  |
| Wikidata 1.34 GB | 12 | gzippy | 2.197 \[2.167, 2.227\] | 6.83 | 3,277 | 3.873 \[3.742, 4.007\] | ahead |
| Wikidata 1.34 GB | 12 | rapidgzip | 2.190 \[2.173, 2.207\] | 7.84 | 3,266 | 3.884 \[3.817, 3.952\] | ahead |
| Wikidata 1.34 GB | 12 | rapidgzip-rust | 2.004 \[1.979, 2.029\] | 4.14 | 1,885 | 4.245 \[4.130, 4.364\] | ahead |
| Wikidata 1.34 GB | 13 | upigz | 8.823 \[8.790, 8.856\] | 12.38 | 1,478 |  |  |
| Wikidata 1.34 GB | 13 | gzippy | 2.180 \[2.160, 2.201\] | 7.19 | 3,418 | 4.047 \[3.965, 4.130\] | ahead |
| Wikidata 1.34 GB | 13 | rapidgzip | 2.164 \[2.144, 2.184\] | 8.23 | 3,315 | 4.078 \[4.013, 4.144\] | ahead |
| Wikidata 1.34 GB | 13 | rapidgzip-rust | 1.982 \[1.964, 2.000\] | 4.19 | 1,907 | 4.452 \[4.369, 4.536\] | ahead |
| Wikidata 1.34 GB | 14 | upigz | 9.121 \[9.081, 9.162\] | 13.43 | 1,479 |  |  |
| Wikidata 1.34 GB | 14 | gzippy | 2.177 \[2.154, 2.201\] | 7.60 | 3,566 | 4.189 \[4.086, 4.295\] | ahead |
| Wikidata 1.34 GB | 14 | rapidgzip | 2.161 \[2.142, 2.181\] | 8.71 | 3,458 | 4.220 \[4.143, 4.299\] | ahead |
| Wikidata 1.34 GB | 14 | rapidgzip-rust | 1.978 \[1.959, 1.998\] | 4.24 | 1,936 | 4.611 \[4.511, 4.713\] | ahead |
| Wikidata 1.34 GB | 15 | upigz | 9.425 \[9.397, 9.452\] | 14.47 | 1,479 |  |  |
| Wikidata 1.34 GB | 15 | gzippy | 2.153 \[2.137, 2.169\] | 8.03 | 3,593 | 4.378 \[4.327, 4.429\] | ahead |
| Wikidata 1.34 GB | 15 | rapidgzip | 2.133 \[2.121, 2.146\] | 9.09 | 3,515 | 4.418 \[4.366, 4.471\] | ahead |
| Wikidata 1.34 GB | 15 | rapidgzip-rust | 1.973 \[1.950, 1.997\] | 4.32 | 1,970 | 4.777 \[4.646, 4.911\] | ahead |
| Wikidata 1.34 GB | 16 | upigz | 9.681 \[9.659, 9.704\] | 15.48 | 1,480 |  |  |
| Wikidata 1.34 GB | 16 | gzippy | 2.148 \[2.134, 2.162\] | 8.54 | 3,770 | 4.506 \[4.452, 4.562\] | ahead |
| Wikidata 1.34 GB | 16 | rapidgzip | 2.129 \[2.121, 2.138\] | 9.42 | 3,631 | 4.546 \[4.496, 4.597\] | ahead |
| Wikidata 1.34 GB | 16 | rapidgzip-rust | 1.927 \[1.902, 1.951\] | 4.31 | 1,999 | 5.025 \[4.888, 5.166\] | ahead |
| Wikidata 1.34 GB | 17 | upigz | 9.951 \[9.908, 9.994\] | 16.51 | 1,481 |  |  |
| Wikidata 1.34 GB | 17 | rapidgzip | 2.133 \[2.123, 2.143\] | 9.72 | 3,664 | 4.666 \[4.620, 4.711\] | ahead |
| Wikidata 1.34 GB | 17 | gzippy | 2.127 \[2.113, 2.142\] | 8.90 | 3,803 | 4.677 \[4.593, 4.763\] | ahead |
| Wikidata 1.34 GB | 17 | rapidgzip-rust | 1.937 \[1.915, 1.958\] | 4.43 | 2,054 | 5.138 \[4.990, 5.290\] | ahead |
| Wikidata 1.34 GB | 18 | upigz | 10.184 \[10.130, 10.238\] | 17.48 | 1,481 |  |  |
| Wikidata 1.34 GB | 18 | gzippy | 2.122 \[2.113, 2.131\] | 9.45 | 3,843 | 4.799 \[4.724, 4.875\] | ahead |
| Wikidata 1.34 GB | 18 | rapidgzip | 2.115 \[2.103, 2.127\] | 10.11 | 3,740 | 4.815 \[4.733, 4.899\] | ahead |
| Wikidata 1.34 GB | 18 | rapidgzip-rust | 1.901 \[1.884, 1.917\] | 4.45 | 2,061 | 5.358 \[5.261, 5.458\] | ahead |
| Wikidata 1.34 GB | 19 | upigz | 10.514 \[10.490, 10.538\] | 18.45 | 1,482 |  |  |
| Wikidata 1.34 GB | 19 | gzippy | 2.112 \[2.104, 2.121\] | 9.86 | 3,854 | 4.978 \[4.918, 5.038\] | ahead |
| Wikidata 1.34 GB | 19 | rapidgzip | 2.092 \[2.083, 2.101\] | 10.43 | 3,803 | 5.026 \[4.989, 5.064\] | ahead |
| Wikidata 1.34 GB | 19 | rapidgzip-rust | 2.015 \[2.005, 2.026\] | 4.53 | 2,020 | 5.217 \[5.162, 5.271\] | ahead |
| Wikidata 1.34 GB | 20 | upigz | 10.634 \[10.562, 10.707\] | 19.34 | 1,483 |  |  |
| Wikidata 1.34 GB | 20 | rapidgzip | 2.092 \[2.080, 2.103\] | 10.70 | 3,826 | 5.084 \[4.971, 5.200\] | ahead |
| Wikidata 1.34 GB | 20 | gzippy | 2.091 \[2.080, 2.102\] | 9.93 | 3,962 | 5.086 \[4.988, 5.186\] | ahead |
| Wikidata 1.34 GB | 20 | rapidgzip-rust | 2.016 \[2.011, 2.022\] | 4.53 | 2,039 | 5.274 \[5.194, 5.355\] | ahead |
| Silesia 212 MB | 1 | libdeflate | 1.023 \[1.015, 1.031\] | 1.00 | 269 | 0.814 \[0.800, 0.828\] | behind |
| Silesia 212 MB | 1 | ISA-L | 0.907 \[0.898, 0.916\] | 1.00 | 269 | 0.918 \[0.898, 0.938\] | behind |
| Silesia 212 MB | 1 | gzippy | 0.884 \[0.878, 0.891\] | 1.00 | 281 | 0.942 \[0.923, 0.961\] | behind |
| Silesia 212 MB | 1 | upigz | 0.833 \[0.827, 0.838\] | 1.00 | 269 |  |  |
| Silesia 212 MB | 1 | rapidgzip | 0.790 \[0.786, 0.795\] | 1.00 | 317 | 1.053 \[1.034, 1.074\] | ahead |
| Silesia 212 MB | 1 | zlib-rs | 0.785 \[0.780, 0.789\] | 1.00 | 269 | 1.061 \[1.041, 1.082\] | ahead |
| Silesia 212 MB | 1 | rapidgzip-rust | 0.777 \[0.772, 0.782\] | 1.00 | 275 | 1.072 \[1.050, 1.094\] | ahead |
| Silesia 212 MB | 1 | zlib-ng | 0.769 \[0.764, 0.774\] | 1.00 | 269 | 1.082 \[1.072, 1.093\] | ahead |
| Silesia 212 MB | 1 | rust-djinn | 0.686 \[0.683, 0.690\] | 1.00 | 269 | 1.213 \[1.192, 1.235\] | ahead |
| Silesia 212 MB | 1 | zune-inflate | 0.555 \[0.552, 0.558\] | 1.00 | 269 | 1.500 \[1.475, 1.525\] | ahead |
| Silesia 212 MB | 2 | rapidgzip | 1.231 \[1.225, 1.238\] | 1.95 | 350 | 0.920 \[0.904, 0.935\] | behind |
| Silesia 212 MB | 2 | upigz | 1.132 \[1.126, 1.139\] | 1.97 | 277 |  |  |
| Silesia 212 MB | 2 | rapidgzip-rust | 1.028 \[1.024, 1.033\] | 2.13 | 323 | 1.101 \[1.083, 1.120\] | ahead |
| Silesia 212 MB | 2 | gzippy | 0.888 \[0.881, 0.895\] | 1.00 | 281 | 1.275 \[1.244, 1.307\] | ahead |
| Silesia 212 MB | 3 | upigz | 1.610 \[1.603, 1.616\] | 2.89 | 282 |  |  |
| Silesia 212 MB | 3 | rapidgzip | 1.582 \[1.575, 1.590\] | 2.77 | 357 | 1.017 \[1.002, 1.032\] | level |
| Silesia 212 MB | 3 | rapidgzip-rust | 1.369 \[1.361, 1.376\] | 3.00 | 345 | 1.176 \[1.161, 1.191\] | ahead |
| Silesia 212 MB | 3 | gzippy | 1.178 \[1.172, 1.184\] | 2.89 | 379 | 1.367 \[1.349, 1.385\] | ahead |
| Silesia 212 MB | 4 | upigz | 2.091 \[2.083, 2.099\] | 3.79 | 284 |  |  |
| Silesia 212 MB | 4 | rapidgzip | 1.852 \[1.849, 1.855\] | 3.67 | 402 | 1.129 \[1.120, 1.139\] | ahead |
| Silesia 212 MB | 4 | rapidgzip-rust | 1.579 \[1.573, 1.586\] | 3.63 | 374 | 1.324 \[1.310, 1.339\] | ahead |
| Silesia 212 MB | 4 | gzippy | 1.508 \[1.498, 1.519\] | 3.76 | 391 | 1.387 \[1.366, 1.407\] | ahead |
| Silesia 212 MB | 5 | upigz | 2.509 \[2.499, 2.519\] | 4.63 | 287 |  |  |
| Silesia 212 MB | 5 | rapidgzip | 2.035 \[2.028, 2.042\] | 4.29 | 438 | 1.233 \[1.216, 1.250\] | ahead |
| Silesia 212 MB | 5 | rapidgzip-rust | 1.724 \[1.715, 1.734\] | 4.13 | 392 | 1.455 \[1.432, 1.478\] | ahead |
| Silesia 212 MB | 5 | gzippy | 1.722 \[1.707, 1.736\] | 4.37 | 409 | 1.457 \[1.429, 1.486\] | ahead |
| Silesia 212 MB | 6 | upigz | 2.961 \[2.925, 2.997\] | 5.48 | 289 |  |  |
| Silesia 212 MB | 6 | rapidgzip | 2.148 \[2.129, 2.167\] | 4.86 | 468 | 1.378 \[1.329, 1.429\] | ahead |
| Silesia 212 MB | 6 | gzippy | 1.844 \[1.835, 1.853\] | 4.71 | 485 | 1.606 \[1.558, 1.655\] | ahead |
| Silesia 212 MB | 6 | rapidgzip-rust | 1.736 \[1.729, 1.742\] | 4.25 | 417 | 1.706 \[1.661, 1.751\] | ahead |
| Silesia 212 MB | 7 | upigz | 3.317 \[3.310, 3.324\] | 6.16 | 291 |  |  |
| Silesia 212 MB | 7 | rapidgzip | 2.364 \[2.349, 2.381\] | 5.02 | 474 | 1.403 \[1.383, 1.423\] | ahead |
| Silesia 212 MB | 7 | gzippy | 1.992 \[1.974, 2.010\] | 5.13 | 456 | 1.665 \[1.631, 1.700\] | ahead |
| Silesia 212 MB | 7 | rapidgzip-rust | 1.726 \[1.716, 1.737\] | 4.39 | 440 | 1.921 \[1.896, 1.947\] | ahead |
| Silesia 212 MB | 8 | upigz | 3.696 \[3.681, 3.711\] | 6.89 | 293 |  |  |
| Silesia 212 MB | 8 | rapidgzip | 2.494 \[2.461, 2.528\] | 5.55 | 497 | 1.482 \[1.433, 1.532\] | ahead |
| Silesia 212 MB | 8 | gzippy | 2.116 \[2.104, 2.128\] | 5.60 | 477 | 1.747 \[1.719, 1.776\] | ahead |
| Silesia 212 MB | 8 | rapidgzip-rust | 1.734 \[1.726, 1.743\] | 4.44 | 447 | 2.131 \[2.103, 2.159\] | ahead |
| Silesia 212 MB | 9 | upigz | 4.114 \[4.101, 4.127\] | 7.72 | 295 |  |  |
| Silesia 212 MB | 9 | rapidgzip | 2.492 \[2.459, 2.526\] | 5.68 | 504 | 1.651 \[1.606, 1.696\] | ahead |
| Silesia 212 MB | 9 | gzippy | 2.091 \[2.067, 2.116\] | 6.22 | 510 | 1.967 \[1.922, 2.014\] | ahead |
| Silesia 212 MB | 9 | rapidgzip-rust | 1.734 \[1.718, 1.751\] | 4.51 | 460 | 2.372 \[2.320, 2.425\] | ahead |
| Silesia 212 MB | 10 | upigz | 3.825 \[3.787, 3.865\] | 9.12 | 280 |  |  |
| Silesia 212 MB | 10 | rapidgzip | 2.348 \[2.294, 2.403\] | 5.66 | 518 | 1.629 \[1.563, 1.698\] | ahead |
| Silesia 212 MB | 10 | gzippy | 2.022 \[1.987, 2.058\] | 6.32 | 517 | 1.891 \[1.798, 1.989\] | ahead |
| Silesia 212 MB | 10 | rapidgzip-rust | 1.652 \[1.636, 1.668\] | 4.47 | 481 | 2.316 \[2.256, 2.377\] | ahead |
| Silesia 212 MB | 11 | upigz | 3.761 \[3.726, 3.797\] | 9.66 | 281 |  |  |
| Silesia 212 MB | 11 | rapidgzip | 2.294 \[2.257, 2.331\] | 5.79 | 539 | 1.640 \[1.568, 1.715\] | ahead |
| Silesia 212 MB | 11 | gzippy | 1.962 \[1.935, 1.989\] | 6.49 | 579 | 1.917 \[1.852, 1.985\] | ahead |
| Silesia 212 MB | 11 | rapidgzip-rust | 1.649 \[1.638, 1.660\] | 4.55 | 494 | 2.281 \[2.227, 2.337\] | ahead |
| Silesia 212 MB | 12 | upigz | 3.807 \[3.770, 3.843\] | 10.41 | 282 |  |  |
| Silesia 212 MB | 12 | rapidgzip | 2.190 \[2.148, 2.234\] | 5.82 | 539 | 1.738 \[1.662, 1.817\] | ahead |
| Silesia 212 MB | 12 | gzippy | 1.955 \[1.931, 1.980\] | 6.81 | 583 | 1.947 \[1.905, 1.990\] | ahead |
| Silesia 212 MB | 12 | rapidgzip-rust | 1.649 \[1.633, 1.664\] | 4.67 | 504 | 2.309 \[2.245, 2.375\] | ahead |
| Silesia 212 MB | 13 | upigz | 3.917 \[3.898, 3.936\] | 11.21 | 283 |  |  |
| Silesia 212 MB | 13 | rapidgzip | 2.183 \[2.149, 2.218\] | 6.17 | 548 | 1.794 \[1.728, 1.863\] | ahead |
| Silesia 212 MB | 13 | gzippy | 1.982 \[1.957, 2.008\] | 7.16 | 587 | 1.976 \[1.910, 2.044\] | ahead |
| Silesia 212 MB | 13 | rapidgzip-rust | 1.648 \[1.636, 1.660\] | 4.80 | 527 | 2.377 \[2.333, 2.421\] | ahead |
| Silesia 212 MB | 14 | upigz | 3.998 \[3.979, 4.017\] | 12.05 | 284 |  |  |
| Silesia 212 MB | 14 | rapidgzip | 2.182 \[2.156, 2.208\] | 6.41 | 555 | 1.833 \[1.783, 1.883\] | ahead |
| Silesia 212 MB | 14 | gzippy | 1.937 \[1.912, 1.961\] | 7.24 | 601 | 2.065 \[2.018, 2.113\] | ahead |
| Silesia 212 MB | 14 | rapidgzip-rust | 1.656 \[1.646, 1.665\] | 4.87 | 530 | 2.415 \[2.377, 2.453\] | ahead |
| Silesia 212 MB | 15 | upigz | 4.099 \[4.077, 4.120\] | 12.86 | 285 |  |  |
| Silesia 212 MB | 15 | rapidgzip | 2.164 \[2.130, 2.198\] | 6.63 | 558 | 1.894 \[1.829, 1.961\] | ahead |
| Silesia 212 MB | 15 | gzippy | 1.932 \[1.912, 1.952\] | 8.14 | 611 | 2.121 \[2.063, 2.181\] | ahead |
| Silesia 212 MB | 15 | rapidgzip-rust | 1.649 \[1.638, 1.660\] | 4.98 | 555 | 2.485 \[2.445, 2.527\] | ahead |
| Silesia 212 MB | 16 | upigz | 4.205 \[4.184, 4.227\] | 13.69 | 285 |  |  |
| Silesia 212 MB | 16 | rapidgzip | 2.167 \[2.149, 2.185\] | 6.86 | 562 | 1.940 \[1.896, 1.986\] | ahead |
| Silesia 212 MB | 16 | gzippy | 1.953 \[1.925, 1.982\] | 8.40 | 616 | 2.153 \[2.076, 2.232\] | ahead |
| Silesia 212 MB | 16 | rapidgzip-rust | 1.658 \[1.653, 1.662\] | 5.09 | 561 | 2.537 \[2.503, 2.572\] | ahead |
| Silesia 212 MB | 17 | upigz | 4.304 \[4.278, 4.329\] | 14.53 | 286 |  |  |
| Silesia 212 MB | 17 | rapidgzip | 2.179 \[2.159, 2.199\] | 6.99 | 562 | 1.975 \[1.934, 2.017\] | ahead |
| Silesia 212 MB | 17 | gzippy | 1.942 \[1.918, 1.966\] | 8.49 | 620 | 2.216 \[2.155, 2.279\] | ahead |
| Silesia 212 MB | 17 | rapidgzip-rust | 1.759 \[1.746, 1.772\] | 4.65 | 464 | 2.447 \[2.405, 2.490\] | ahead |
| Silesia 212 MB | 18 | upigz | 4.413 \[4.390, 4.435\] | 15.33 | 287 |  |  |
| Silesia 212 MB | 18 | rapidgzip | 2.189 \[2.160, 2.219\] | 6.96 | 563 | 2.015 \[1.955, 2.078\] | ahead |
| Silesia 212 MB | 18 | gzippy | 1.934 \[1.912, 1.956\] | 8.73 | 622 | 2.281 \[2.209, 2.356\] | ahead |
| Silesia 212 MB | 18 | rapidgzip-rust | 1.780 \[1.771, 1.788\] | 4.68 | 465 | 2.479 \[2.447, 2.513\] | ahead |
| Silesia 212 MB | 19 | upigz | 4.486 \[4.459, 4.513\] | 16.12 | 288 |  |  |
| Silesia 212 MB | 19 | rapidgzip | 2.285 \[2.249, 2.322\] | 7.68 | 563 | 1.963 \[1.901, 2.027\] | ahead |
| Silesia 212 MB | 19 | gzippy | 1.933 \[1.913, 1.952\] | 8.88 | 627 | 2.321 \[2.269, 2.375\] | ahead |
| Silesia 212 MB | 19 | rapidgzip-rust | 1.769 \[1.755, 1.783\] | 4.65 | 466 | 2.536 \[2.491, 2.583\] | ahead |
| Silesia 212 MB | 20 | upigz | 4.557 \[4.540, 4.573\] | 16.88 | 289 |  |  |
| Silesia 212 MB | 20 | rapidgzip | 2.271 \[2.245, 2.298\] | 7.65 | 563 | 2.006 \[1.951, 2.063\] | ahead |
| Silesia 212 MB | 20 | gzippy | 1.892 \[1.877, 1.908\] | 8.86 | 626 | 2.408 \[2.372, 2.445\] | ahead |
| Silesia 212 MB | 20 | rapidgzip-rust | 1.767 \[1.756, 1.777\] | 4.66 | 467 | 2.579 \[2.544, 2.615\] | ahead |

upigz against its own duplicate: Wikidata 268 MB 0.994 \[0.960, 1.029\]; Wikidata 1.34 GB 1.003 \[0.983, 1.023\]; Silesia 212 MB 0.984 \[0.971, 0.997\].

#### Bounded streaming

| File | Workers | Decoder | GB/s \[95%\] | CPUs | Peak MiB | upigz over it | Verdict on upigz |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Wikidata 268 MB | 1 | gzippy | 1.706 \[1.693, 1.719\] | 1.00 | 46 | 0.928 \[0.910, 0.946\] | behind |
| Wikidata 268 MB | 1 | ISA-L | 1.623 \[1.617, 1.628\] | 1.00 | 40 | 0.975 \[0.966, 0.984\] | level |
| Wikidata 268 MB | 1 | upigz | 1.582 \[1.575, 1.589\] | 1.00 | 40 |  |  |
| Wikidata 268 MB | 1 | rapidgzip-rust | 1.463 \[1.457, 1.470\] | 1.00 | 46 | 1.081 \[1.068, 1.095\] | ahead |
| Wikidata 268 MB | 1 | zlib-rs | 1.449 \[1.443, 1.456\] | 1.00 | 40 | 1.092 \[1.081, 1.103\] | ahead |
| Wikidata 268 MB | 1 | zlib-ng | 1.427 \[1.422, 1.432\] | 1.00 | 40 | 1.109 \[1.098, 1.120\] | ahead |
| Wikidata 268 MB | 1 | rapidgzip | 1.316 \[1.311, 1.321\] | 1.00 | 108 | 1.203 \[1.189, 1.216\] | ahead |
| Wikidata 268 MB | 2 | upigz | 2.357 \[2.345, 2.370\] | 2.00 | 54 |  |  |
| Wikidata 268 MB | 2 | gzippy | 1.709 \[1.701, 1.718\] | 1.00 | 46 | 1.379 \[1.359, 1.400\] | ahead |
| Wikidata 268 MB | 2 | rapidgzip | 1.648 \[1.641, 1.656\] | 1.95 | 188 | 1.430 \[1.413, 1.447\] | ahead |
| Wikidata 268 MB | 2 | rapidgzip-rust | 1.548 \[1.542, 1.554\] | 2.04 | 125 | 1.523 \[1.499, 1.547\] | ahead |
| Wikidata 268 MB | 3 | upigz | 3.306 \[3.300, 3.313\] | 2.90 | 64 |  |  |
| Wikidata 268 MB | 3 | rapidgzip-rust | 2.021 \[2.015, 2.027\] | 2.99 | 160 | 1.636 \[1.627, 1.645\] | ahead |
| Wikidata 268 MB | 3 | rapidgzip | 1.749 \[1.745, 1.753\] | 2.78 | 250 | 1.890 \[1.877, 1.903\] | ahead |
| Wikidata 268 MB | 3 | gzippy | 1.703 \[1.697, 1.710\] | 1.00 | 46 | 1.941 \[1.927, 1.956\] | ahead |
| Wikidata 268 MB | 4 | upigz | 4.237 \[4.226, 4.247\] | 3.74 | 65 |  |  |
| Wikidata 268 MB | 4 | rapidgzip-rust | 2.417 \[2.408, 2.426\] | 3.87 | 205 | 1.753 \[1.737, 1.769\] | ahead |
| Wikidata 268 MB | 4 | rapidgzip | 1.929 \[1.921, 1.937\] | 3.49 | 307 | 2.196 \[2.175, 2.217\] | ahead |
| Wikidata 268 MB | 4 | gzippy | 1.708 \[1.698, 1.717\] | 1.00 | 46 | 2.481 \[2.455, 2.508\] | ahead |
| Wikidata 268 MB | 5 | upigz | 5.088 \[5.062, 5.114\] | 4.65 | 76 |  |  |
| Wikidata 268 MB | 5 | rapidgzip-rust | 2.628 \[2.618, 2.637\] | 4.71 | 238 | 1.936 \[1.915, 1.958\] | ahead |
| Wikidata 268 MB | 5 | rapidgzip | 2.144 \[2.137, 2.150\] | 4.15 | 361 | 2.373 \[2.343, 2.404\] | ahead |
| Wikidata 268 MB | 5 | gzippy | 1.705 \[1.695, 1.715\] | 1.00 | 46 | 2.985 \[2.934, 3.036\] | ahead |
| Wikidata 268 MB | 6 | upigz | 5.915 \[5.900, 5.930\] | 5.38 | 78 |  |  |
| Wikidata 268 MB | 6 | rapidgzip-rust | 2.635 \[2.625, 2.646\] | 4.71 | 238 | 2.244 \[2.222, 2.267\] | ahead |
| Wikidata 268 MB | 6 | gzippy | 2.462 \[2.444, 2.480\] | 4.95 | 359 | 2.403 \[2.368, 2.438\] | ahead |
| Wikidata 268 MB | 6 | rapidgzip | 2.310 \[2.291, 2.329\] | 4.63 | 421 | 2.561 \[2.512, 2.610\] | ahead |
| Wikidata 268 MB | 7 | upigz | 6.556 \[6.520, 6.593\] | 6.08 | 87 |  |  |
| Wikidata 268 MB | 7 | gzippy | 2.817 \[2.808, 2.827\] | 5.98 | 365 | 2.327 \[2.292, 2.363\] | ahead |
| Wikidata 268 MB | 7 | rapidgzip-rust | 2.720 \[2.705, 2.734\] | 5.52 | 275 | 2.411 \[2.370, 2.453\] | ahead |
| Wikidata 268 MB | 7 | rapidgzip | 2.552 \[2.539, 2.565\] | 5.48 | 445 | 2.569 \[2.531, 2.607\] | ahead |
| Wikidata 268 MB | 8 | upigz | 7.217 \[7.168, 7.267\] | 6.82 | 91 |  |  |
| Wikidata 268 MB | 8 | rapidgzip | 2.855 \[2.831, 2.879\] | 6.53 | 468 | 2.528 \[2.473, 2.584\] | ahead |
| Wikidata 268 MB | 8 | gzippy | 2.796 \[2.786, 2.806\] | 6.26 | 319 | 2.582 \[2.540, 2.624\] | ahead |
| Wikidata 268 MB | 8 | rapidgzip-rust | 2.715 \[2.704, 2.727\] | 5.51 | 276 | 2.658 \[2.615, 2.702\] | ahead |
| Wikidata 268 MB | 9 | upigz | 7.475 \[7.415, 7.535\] | 7.40 | 100 |  |  |
| Wikidata 268 MB | 9 | gzippy | 3.376 \[3.354, 3.399\] | 7.77 | 399 | 2.214 \[2.171, 2.258\] | ahead |
| Wikidata 268 MB | 9 | rapidgzip | 2.970 \[2.940, 3.001\] | 7.25 | 508 | 2.517 \[2.444, 2.592\] | ahead |
| Wikidata 268 MB | 9 | rapidgzip-rust | 2.713 \[2.701, 2.725\] | 5.50 | 274 | 2.755 \[2.701, 2.811\] | ahead |
| Wikidata 268 MB | 10 | upigz | 9.269 \[9.166, 9.373\] | 9.11 | 61 |  |  |
| Wikidata 268 MB | 10 | gzippy | 3.371 \[3.333, 3.409\] | 8.14 | 438 | 2.750 \[2.659, 2.844\] | ahead |
| Wikidata 268 MB | 10 | rapidgzip | 2.861 \[2.828, 2.895\] | 7.00 | 527 | 3.239 \[3.134, 3.348\] | ahead |
| Wikidata 268 MB | 10 | rapidgzip-rust | 2.697 \[2.688, 2.705\] | 6.11 | 314 | 3.437 \[3.365, 3.512\] | ahead |
| Wikidata 268 MB | 11 | upigz | 9.337 \[9.276, 9.397\] | 9.80 | 64 |  |  |
| Wikidata 268 MB | 11 | gzippy | 3.344 \[3.299, 3.390\] | 8.70 | 497 | 2.792 \[2.709, 2.878\] | ahead |
| Wikidata 268 MB | 11 | rapidgzip | 2.897 \[2.865, 2.929\] | 7.28 | 521 | 3.223 \[3.124, 3.326\] | ahead |
| Wikidata 268 MB | 11 | rapidgzip-rust | 2.699 \[2.690, 2.708\] | 6.15 | 311 | 3.459 \[3.416, 3.503\] | ahead |
| Wikidata 268 MB | 12 | upigz | 9.444 \[9.394, 9.493\] | 10.54 | 66 |  |  |
| Wikidata 268 MB | 12 | gzippy | 3.300 \[3.261, 3.339\] | 9.22 | 517 | 2.862 \[2.796, 2.929\] | ahead |
| Wikidata 268 MB | 12 | rapidgzip | 2.861 \[2.831, 2.892\] | 7.36 | 522 | 3.300 \[3.222, 3.381\] | ahead |
| Wikidata 268 MB | 12 | rapidgzip-rust | 2.691 \[2.678, 2.704\] | 6.10 | 309 | 3.509 \[3.459, 3.560\] | ahead |
| Wikidata 268 MB | 13 | upigz | 9.664 \[9.631, 9.697\] | 11.32 | 67 |  |  |
| Wikidata 268 MB | 13 | gzippy | 3.685 \[3.653, 3.717\] | 10.77 | 405 | 2.623 \[2.577, 2.669\] | ahead |
| Wikidata 268 MB | 13 | rapidgzip | 3.001 \[2.974, 3.029\] | 8.78 | 532 | 3.220 \[3.155, 3.286\] | ahead |
| Wikidata 268 MB | 13 | rapidgzip-rust | 2.659 \[2.650, 2.668\] | 6.48 | 350 | 3.635 \[3.599, 3.671\] | ahead |
| Wikidata 268 MB | 14 | upigz | 9.862 \[9.819, 9.905\] | 12.13 | 68 |  |  |
| Wikidata 268 MB | 14 | gzippy | 3.703 \[3.675, 3.732\] | 11.41 | 437 | 2.663 \[2.625, 2.702\] | ahead |
| Wikidata 268 MB | 14 | rapidgzip | 2.970 \[2.949, 2.991\] | 8.77 | 529 | 3.320 \[3.271, 3.371\] | ahead |
| Wikidata 268 MB | 14 | rapidgzip-rust | 2.669 \[2.661, 2.677\] | 6.51 | 354 | 3.695 \[3.660, 3.730\] | ahead |
| Wikidata 268 MB | 15 | upigz | 10.009 \[9.962, 10.057\] | 12.90 | 70 |  |  |
| Wikidata 268 MB | 15 | gzippy | 3.685 \[3.651, 3.719\] | 12.03 | 456 | 2.716 \[2.657, 2.777\] | ahead |
| Wikidata 268 MB | 15 | rapidgzip | 2.959 \[2.938, 2.980\] | 8.74 | 530 | 3.383 \[3.326, 3.440\] | ahead |
| Wikidata 268 MB | 15 | rapidgzip-rust | 2.662 \[2.654, 2.671\] | 6.45 | 351 | 3.759 \[3.718, 3.801\] | ahead |
| Wikidata 268 MB | 16 | upigz | 10.202 \[10.159, 10.245\] | 13.63 | 69 |  |  |
| Wikidata 268 MB | 16 | gzippy | 3.734 \[3.702, 3.765\] | 12.82 | 472 | 2.732 \[2.671, 2.795\] | ahead |
| Wikidata 268 MB | 16 | rapidgzip | 3.162 \[3.140, 3.184\] | 10.91 | 537 | 3.226 \[3.161, 3.293\] | ahead |
| Wikidata 268 MB | 16 | rapidgzip-rust | 2.664 \[2.654, 2.675\] | 6.49 | 367 | 3.829 \[3.793, 3.865\] | ahead |
| Wikidata 268 MB | 17 | upigz | 10.354 \[10.312, 10.396\] | 14.40 | 68 |  |  |
| Wikidata 268 MB | 17 | gzippy | 3.762 \[3.733, 3.791\] | 13.52 | 497 | 2.752 \[2.703, 2.802\] | ahead |
| Wikidata 268 MB | 17 | rapidgzip | 3.142 \[3.129, 3.154\] | 10.92 | 537 | 3.296 \[3.262, 3.329\] | ahead |
| Wikidata 268 MB | 17 | rapidgzip-rust | 2.622 \[2.613, 2.632\] | 6.90 | 387 | 3.948 \[3.903, 3.994\] | ahead |
| Wikidata 268 MB | 18 | upigz | 10.524 \[10.496, 10.553\] | 15.14 | 70 |  |  |
| Wikidata 268 MB | 18 | gzippy | 3.790 \[3.767, 3.812\] | 14.42 | 509 | 2.777 \[2.739, 2.816\] | ahead |
| Wikidata 268 MB | 18 | rapidgzip | 3.136 \[3.120, 3.152\] | 10.92 | 537 | 3.356 \[3.315, 3.398\] | ahead |
| Wikidata 268 MB | 18 | rapidgzip-rust | 2.622 \[2.611, 2.632\] | 6.91 | 396 | 4.015 \[3.974, 4.055\] | ahead |
| Wikidata 268 MB | 19 | upigz | 10.645 \[10.609, 10.681\] | 15.77 | 70 |  |  |
| Wikidata 268 MB | 19 | gzippy | 3.822 \[3.802, 3.842\] | 15.10 | 516 | 2.785 \[2.753, 2.817\] | ahead |
| Wikidata 268 MB | 19 | rapidgzip | 3.130 \[3.110, 3.150\] | 10.98 | 537 | 3.401 \[3.359, 3.444\] | ahead |
| Wikidata 268 MB | 19 | rapidgzip-rust | 2.623 \[2.614, 2.633\] | 6.84 | 390 | 4.058 \[4.022, 4.094\] | ahead |
| Wikidata 268 MB | 20 | upigz | 10.210 \[10.150, 10.270\] | 15.12 | 68 |  |  |
| Wikidata 268 MB | 20 | gzippy | 3.764 \[3.740, 3.789\] | 15.51 | 574 | 2.712 \[2.667, 2.758\] | ahead |
| Wikidata 268 MB | 20 | rapidgzip | 3.423 \[3.415, 3.431\] | 14.27 | 545 | 2.983 \[2.948, 3.018\] | ahead |
| Wikidata 268 MB | 20 | rapidgzip-rust | 2.623 \[2.613, 2.633\] | 6.87 | 390 | 3.892 \[3.846, 3.939\] | ahead |
| Wikidata 1.34 GB | 1 | gzippy | 1.826 \[1.824, 1.828\] | 1.00 | 194 | 0.919 \[0.916, 0.922\] | behind |
| Wikidata 1.34 GB | 1 | ISA-L | 1.705 \[1.704, 1.707\] | 1.00 | 188 | 0.984 \[0.981, 0.986\] | level |
| Wikidata 1.34 GB | 1 | upigz | 1.678 \[1.676, 1.679\] | 1.00 | 188 |  |  |
| Wikidata 1.34 GB | 1 | rapidgzip-rust | 1.561 \[1.560, 1.562\] | 1.00 | 193 | 1.075 \[1.072, 1.078\] | ahead |
| Wikidata 1.34 GB | 1 | rapidgzip | 1.461 \[1.459, 1.464\] | 1.00 | 264 | 1.148 \[1.144, 1.152\] | ahead |
| Wikidata 1.34 GB | 2 | upigz | 2.631 \[2.613, 2.650\] | 2.05 | 202 |  |  |
| Wikidata 1.34 GB | 2 | rapidgzip | 1.908 \[1.906, 1.909\] | 1.99 | 365 | 1.379 \[1.358, 1.401\] | ahead |
| Wikidata 1.34 GB | 2 | gzippy | 1.826 \[1.824, 1.828\] | 1.00 | 194 | 1.441 \[1.418, 1.463\] | ahead |
| Wikidata 1.34 GB | 2 | rapidgzip-rust | 1.807 \[1.802, 1.811\] | 2.11 | 278 | 1.456 \[1.435, 1.478\] | ahead |
| Wikidata 1.34 GB | 3 | upigz | 3.650 \[3.648, 3.653\] | 2.99 | 212 |  |  |
| Wikidata 1.34 GB | 3 | rapidgzip-rust | 2.370 \[2.364, 2.377\] | 3.18 | 318 | 1.540 \[1.531, 1.549\] | ahead |
| Wikidata 1.34 GB | 3 | rapidgzip | 1.964 \[1.956, 1.972\] | 2.94 | 454 | 1.858 \[1.841, 1.876\] | ahead |
| Wikidata 1.34 GB | 3 | gzippy | 1.829 \[1.827, 1.831\] | 1.00 | 194 | 1.996 \[1.991, 2.001\] | ahead |
| Wikidata 1.34 GB | 4 | upigz | 4.763 \[4.757, 4.769\] | 3.95 | 214 |  |  |
| Wikidata 1.34 GB | 4 | rapidgzip-rust | 2.873 \[2.865, 2.882\] | 4.28 | 366 | 1.658 \[1.648, 1.667\] | ahead |
| Wikidata 1.34 GB | 4 | rapidgzip | 2.201 \[2.199, 2.204\] | 3.86 | 547 | 2.164 \[2.155, 2.172\] | ahead |
| Wikidata 1.34 GB | 4 | gzippy | 1.828 \[1.826, 1.830\] | 1.00 | 194 | 2.606 \[2.596, 2.615\] | ahead |
| Wikidata 1.34 GB | 5 | upigz | 5.817 \[5.806, 5.828\] | 4.93 | 225 |  |  |
| Wikidata 1.34 GB | 5 | rapidgzip-rust | 3.220 \[3.216, 3.224\] | 5.38 | 398 | 1.807 \[1.799, 1.814\] | ahead |
| Wikidata 1.34 GB | 5 | rapidgzip | 2.523 \[2.517, 2.529\] | 4.77 | 636 | 2.306 \[2.294, 2.318\] | ahead |
| Wikidata 1.34 GB | 5 | gzippy | 1.830 \[1.828, 1.831\] | 1.00 | 194 | 3.179 \[3.168, 3.191\] | ahead |
| Wikidata 1.34 GB | 6 | upigz | 6.941 \[6.935, 6.946\] | 5.86 | 227 |  |  |
| Wikidata 1.34 GB | 6 | rapidgzip-rust | 3.317 \[3.313, 3.321\] | 6.46 | 445 | 2.093 \[2.087, 2.098\] | ahead |
| Wikidata 1.34 GB | 6 | rapidgzip | 2.891 \[2.884, 2.898\] | 5.59 | 705 | 2.401 \[2.389, 2.413\] | ahead |
| Wikidata 1.34 GB | 6 | gzippy | 2.889 \[2.874, 2.905\] | 5.59 | 728 | 2.402 \[2.376, 2.429\] | ahead |
| Wikidata 1.34 GB | 7 | upigz | 7.972 \[7.954, 7.989\] | 6.80 | 237 |  |  |
| Wikidata 1.34 GB | 7 | rapidgzip-rust | 3.309 \[3.305, 3.312\] | 7.32 | 488 | 2.409 \[2.399, 2.420\] | ahead |
| Wikidata 1.34 GB | 7 | gzippy | 3.248 \[3.231, 3.266\] | 6.41 | 830 | 2.454 \[2.427, 2.481\] | ahead |
| Wikidata 1.34 GB | 7 | rapidgzip | 3.219 \[3.211, 3.227\] | 6.37 | 810 | 2.476 \[2.460, 2.493\] | ahead |
| Wikidata 1.34 GB | 8 | upigz | 8.991 \[8.967, 9.014\] | 7.72 | 240 |  |  |
| Wikidata 1.34 GB | 8 | gzippy | 3.556 \[3.541, 3.571\] | 7.25 | 906 | 2.528 \[2.504, 2.553\] | ahead |
| Wikidata 1.34 GB | 8 | rapidgzip | 3.504 \[3.491, 3.516\] | 7.20 | 988 | 2.566 \[2.546, 2.586\] | ahead |
| Wikidata 1.34 GB | 8 | rapidgzip-rust | 3.285 \[3.282, 3.288\] | 7.79 | 534 | 2.737 \[2.721, 2.753\] | ahead |
| Wikidata 1.34 GB | 9 | upigz | 9.715 \[9.630, 9.801\] | 8.60 | 250 |  |  |
| Wikidata 1.34 GB | 9 | gzippy | 3.813 \[3.795, 3.831\] | 8.09 | 1,038 | 2.548 \[2.497, 2.600\] | ahead |
| Wikidata 1.34 GB | 9 | rapidgzip | 3.762 \[3.748, 3.776\] | 8.15 | 1,106 | 2.583 \[2.541, 2.624\] | ahead |
| Wikidata 1.34 GB | 9 | rapidgzip-rust | 3.273 \[3.268, 3.278\] | 7.98 | 577 | 2.969 \[2.915, 3.023\] | ahead |
| Wikidata 1.34 GB | 10 | upigz | 10.725 \[10.663, 10.787\] | 9.82 | 211 |  |  |
| Wikidata 1.34 GB | 10 | gzippy | 3.970 \[3.926, 4.014\] | 8.93 | 1,298 | 2.702 \[2.632, 2.774\] | ahead |
| Wikidata 1.34 GB | 10 | rapidgzip | 3.817 \[3.794, 3.839\] | 8.99 | 1,223 | 2.810 \[2.758, 2.863\] | ahead |
| Wikidata 1.34 GB | 10 | rapidgzip-rust | 3.244 \[3.240, 3.247\] | 8.06 | 609 | 3.307 \[3.269, 3.345\] | ahead |
| Wikidata 1.34 GB | 11 | upigz | 10.767 \[10.699, 10.835\] | 10.63 | 215 |  |  |
| Wikidata 1.34 GB | 11 | gzippy | 3.895 \[3.855, 3.935\] | 9.75 | 1,453 | 2.764 \[2.695, 2.835\] | ahead |
| Wikidata 1.34 GB | 11 | rapidgzip | 3.756 \[3.733, 3.779\] | 9.97 | 1,332 | 2.866 \[2.839, 2.894\] | ahead |
| Wikidata 1.34 GB | 11 | rapidgzip-rust | 3.231 \[3.228, 3.234\] | 8.12 | 649 | 3.333 \[3.290, 3.375\] | ahead |
| Wikidata 1.34 GB | 12 | upigz | 10.981 \[10.941, 11.022\] | 11.49 | 218 |  |  |
| Wikidata 1.34 GB | 12 | gzippy | 3.963 \[3.922, 4.003\] | 10.54 | 1,534 | 2.771 \[2.702, 2.842\] | ahead |
| Wikidata 1.34 GB | 12 | rapidgzip | 3.760 \[3.747, 3.773\] | 10.84 | 1,431 | 2.920 \[2.887, 2.954\] | ahead |
| Wikidata 1.34 GB | 12 | rapidgzip-rust | 3.225 \[3.222, 3.229\] | 8.20 | 690 | 3.405 \[3.377, 3.433\] | ahead |
| Wikidata 1.34 GB | 13 | upigz | 11.283 \[11.233, 11.332\] | 12.49 | 218 |  |  |
| Wikidata 1.34 GB | 13 | gzippy | 4.056 \[4.015, 4.097\] | 11.43 | 1,591 | 2.782 \[2.712, 2.853\] | ahead |
| Wikidata 1.34 GB | 13 | rapidgzip | 3.802 \[3.790, 3.813\] | 11.75 | 1,533 | 2.968 \[2.941, 2.995\] | ahead |
| Wikidata 1.34 GB | 13 | rapidgzip-rust | 3.220 \[3.216, 3.224\] | 8.19 | 715 | 3.504 \[3.468, 3.539\] | ahead |
| Wikidata 1.34 GB | 14 | upigz | 11.641 \[11.611, 11.671\] | 13.49 | 217 |  |  |
| Wikidata 1.34 GB | 14 | gzippy | 4.123 \[4.094, 4.154\] | 12.26 | 1,651 | 2.823 \[2.778, 2.869\] | ahead |
| Wikidata 1.34 GB | 14 | rapidgzip | 3.812 \[3.799, 3.826\] | 12.54 | 1,606 | 3.054 \[3.026, 3.081\] | ahead |
| Wikidata 1.34 GB | 14 | rapidgzip-rust | 3.220 \[3.216, 3.223\] | 8.27 | 765 | 3.616 \[3.596, 3.635\] | ahead |
| Wikidata 1.34 GB | 15 | upigz | 11.957 \[11.930, 11.984\] | 14.47 | 220 |  |  |
| Wikidata 1.34 GB | 15 | gzippy | 4.151 \[4.128, 4.174\] | 13.14 | 1,753 | 2.881 \[2.848, 2.913\] | ahead |
| Wikidata 1.34 GB | 15 | rapidgzip | 3.817 \[3.805, 3.828\] | 13.29 | 1,726 | 3.133 \[3.108, 3.158\] | ahead |
| Wikidata 1.34 GB | 15 | rapidgzip-rust | 3.207 \[3.203, 3.212\] | 8.33 | 788 | 3.728 \[3.703, 3.754\] | ahead |
| Wikidata 1.34 GB | 16 | upigz | 12.205 \[12.174, 12.236\] | 15.43 | 220 |  |  |
| Wikidata 1.34 GB | 16 | gzippy | 4.159 \[4.131, 4.187\] | 13.89 | 1,726 | 2.934 \[2.898, 2.971\] | ahead |
| Wikidata 1.34 GB | 16 | rapidgzip | 3.821 \[3.808, 3.834\] | 14.15 | 1,882 | 3.194 \[3.171, 3.218\] | ahead |
| Wikidata 1.34 GB | 16 | rapidgzip-rust | 3.201 \[3.196, 3.206\] | 8.35 | 836 | 3.813 \[3.791, 3.835\] | ahead |
| Wikidata 1.34 GB | 17 | upigz | 12.452 \[12.416, 12.488\] | 16.36 | 216 |  |  |
| Wikidata 1.34 GB | 17 | gzippy | 4.116 \[4.075, 4.158\] | 14.60 | 1,984 | 3.025 \[2.963, 3.088\] | ahead |
| Wikidata 1.34 GB | 17 | rapidgzip | 3.842 \[3.829, 3.856\] | 14.95 | 2,019 | 3.241 \[3.211, 3.271\] | ahead |
| Wikidata 1.34 GB | 17 | rapidgzip-rust | 3.201 \[3.197, 3.206\] | 8.43 | 878 | 3.890 \[3.866, 3.913\] | ahead |
| Wikidata 1.34 GB | 18 | upigz | 12.718 \[12.688, 12.747\] | 17.29 | 220 |  |  |
| Wikidata 1.34 GB | 18 | gzippy | 4.142 \[4.108, 4.176\] | 15.52 | 1,781 | 3.071 \[3.024, 3.118\] | ahead |
| Wikidata 1.34 GB | 18 | rapidgzip | 3.891 \[3.878, 3.904\] | 15.94 | 2,164 | 3.269 \[3.236, 3.302\] | ahead |
| Wikidata 1.34 GB | 18 | rapidgzip-rust | 3.192 \[3.186, 3.198\] | 8.46 | 892 | 3.984 \[3.960, 4.008\] | ahead |
| Wikidata 1.34 GB | 19 | upigz | 12.955 \[12.942, 12.968\] | 18.19 | 217 |  |  |
| Wikidata 1.34 GB | 19 | gzippy | 4.120 \[4.082, 4.157\] | 16.38 | 1,939 | 3.145 \[3.088, 3.203\] | ahead |
| Wikidata 1.34 GB | 19 | rapidgzip | 3.881 \[3.872, 3.890\] | 16.98 | 2,305 | 3.338 \[3.324, 3.353\] | ahead |
| Wikidata 1.34 GB | 19 | rapidgzip-rust | 3.201 \[3.196, 3.205\] | 8.68 | 862 | 4.048 \[4.031, 4.064\] | ahead |
| Wikidata 1.34 GB | 20 | upigz | 12.213 \[12.167, 12.259\] | 17.06 | 218 |  |  |
| Wikidata 1.34 GB | 20 | gzippy | 4.073 \[4.034, 4.111\] | 17.21 | 1,929 | 2.999 \[2.930, 3.069\] | ahead |
| Wikidata 1.34 GB | 20 | rapidgzip | 3.913 \[3.901, 3.924\] | 17.85 | 2,391 | 3.121 \[3.091, 3.152\] | ahead |
| Wikidata 1.34 GB | 20 | rapidgzip-rust | 3.197 \[3.192, 3.202\] | 8.66 | 881 | 3.820 \[3.791, 3.849\] | ahead |
| Silesia 212 MB | 1 | ISA-L | 1.133 \[1.129, 1.137\] | 1.00 | 67 | 0.889 \[0.882, 0.897\] | behind |
| Silesia 212 MB | 1 | gzippy | 1.124 \[1.118, 1.130\] | 1.00 | 79 | 0.896 \[0.884, 0.909\] | behind |
| Silesia 212 MB | 1 | upigz | 1.007 \[1.004, 1.011\] | 1.00 | 67 |  |  |
| Silesia 212 MB | 1 | rapidgzip | 0.985 \[0.982, 0.988\] | 1.00 | 119 | 1.023 \[1.015, 1.031\] | level |
| Silesia 212 MB | 1 | rapidgzip-rust | 0.950 \[0.947, 0.952\] | 1.00 | 72 | 1.061 \[1.051, 1.070\] | ahead |
| Silesia 212 MB | 1 | zlib-rs | 0.940 \[0.936, 0.944\] | 1.00 | 67 | 1.071 \[1.058, 1.085\] | ahead |
| Silesia 212 MB | 1 | zlib-ng | 0.914 \[0.911, 0.917\] | 1.00 | 67 | 1.102 \[1.094, 1.110\] | ahead |
| Silesia 212 MB | 2 | rapidgzip | 1.436 \[1.430, 1.441\] | 1.97 | 149 | 0.913 \[0.905, 0.921\] | behind |
| Silesia 212 MB | 2 | upigz | 1.311 \[1.305, 1.316\] | 2.06 | 86 |  |  |
| Silesia 212 MB | 2 | gzippy | 1.124 \[1.119, 1.128\] | 1.00 | 79 | 1.166 \[1.155, 1.178\] | ahead |
| Silesia 212 MB | 2 | rapidgzip-rust | 1.114 \[1.111, 1.116\] | 1.99 | 155 | 1.177 \[1.167, 1.187\] | ahead |
| Silesia 212 MB | 3 | rapidgzip | 1.846 \[1.842, 1.850\] | 2.87 | 180 | 0.966 \[0.961, 0.972\] | level |
| Silesia 212 MB | 3 | upigz | 1.784 \[1.781, 1.787\] | 2.90 | 99 |  |  |
| Silesia 212 MB | 3 | rapidgzip-rust | 1.555 \[1.550, 1.560\] | 2.91 | 182 | 1.147 \[1.138, 1.156\] | ahead |
| Silesia 212 MB | 3 | gzippy | 1.413 \[1.412, 1.414\] | 2.87 | 174 | 1.263 \[1.259, 1.267\] | ahead |
| Silesia 212 MB | 4 | upigz | 2.292 \[2.290, 2.295\] | 3.77 | 102 |  |  |
| Silesia 212 MB | 4 | rapidgzip | 2.222 \[2.219, 2.225\] | 3.73 | 201 | 1.032 \[1.027, 1.036\] | level |
| Silesia 212 MB | 4 | gzippy | 1.878 \[1.874, 1.881\] | 3.86 | 182 | 1.221 \[1.216, 1.226\] | ahead |
| Silesia 212 MB | 4 | rapidgzip-rust | 1.875 \[1.868, 1.881\] | 3.69 | 196 | 1.223 \[1.213, 1.232\] | ahead |
| Silesia 212 MB | 5 | upigz | 2.738 \[2.723, 2.752\] | 4.58 | 114 |  |  |
| Silesia 212 MB | 5 | rapidgzip | 2.475 \[2.469, 2.480\] | 4.46 | 229 | 1.106 \[1.095, 1.118\] | ahead |
| Silesia 212 MB | 5 | rapidgzip-rust | 2.151 \[2.144, 2.158\] | 4.41 | 230 | 1.273 \[1.255, 1.291\] | ahead |
| Silesia 212 MB | 5 | gzippy | 2.141 \[2.134, 2.149\] | 4.53 | 225 | 1.278 \[1.263, 1.293\] | ahead |
| Silesia 212 MB | 6 | upigz | 3.214 \[3.208, 3.219\] | 5.38 | 116 |  |  |
| Silesia 212 MB | 6 | rapidgzip | 2.771 \[2.768, 2.774\] | 4.97 | 244 | 1.160 \[1.156, 1.163\] | ahead |
| Silesia 212 MB | 6 | gzippy | 2.326 \[2.321, 2.332\] | 5.00 | 233 | 1.381 \[1.375, 1.388\] | ahead |
| Silesia 212 MB | 6 | rapidgzip-rust | 2.305 \[2.295, 2.314\] | 4.94 | 238 | 1.394 \[1.383, 1.405\] | ahead |
| Silesia 212 MB | 7 | upigz | 3.590 \[3.583, 3.598\] | 6.08 | 124 |  |  |
| Silesia 212 MB | 7 | rapidgzip | 2.991 \[2.986, 2.995\] | 5.41 | 251 | 1.201 \[1.194, 1.207\] | ahead |
| Silesia 212 MB | 7 | gzippy | 2.437 \[2.430, 2.445\] | 5.34 | 251 | 1.473 \[1.461, 1.485\] | ahead |
| Silesia 212 MB | 7 | rapidgzip-rust | 2.429 \[2.419, 2.439\] | 5.51 | 255 | 1.478 \[1.466, 1.490\] | ahead |
| Silesia 212 MB | 8 | upigz | 4.006 \[3.999, 4.013\] | 6.84 | 130 |  |  |
| Silesia 212 MB | 8 | rapidgzip | 3.384 \[3.366, 3.403\] | 6.42 | 270 | 1.184 \[1.169, 1.198\] | ahead |
| Silesia 212 MB | 8 | gzippy | 2.780 \[2.760, 2.800\] | 6.17 | 272 | 1.441 \[1.418, 1.464\] | ahead |
| Silesia 212 MB | 8 | rapidgzip-rust | 2.510 \[2.498, 2.522\] | 5.99 | 278 | 1.596 \[1.580, 1.612\] | ahead |
| Silesia 212 MB | 9 | upigz | 4.373 \[4.358, 4.388\] | 7.55 | 135 |  |  |
| Silesia 212 MB | 9 | rapidgzip | 3.234 \[3.226, 3.243\] | 6.33 | 293 | 1.352 \[1.338, 1.366\] | ahead |
| Silesia 212 MB | 9 | gzippy | 2.983 \[2.967, 2.999\] | 7.53 | 300 | 1.466 \[1.450, 1.482\] | ahead |
| Silesia 212 MB | 9 | rapidgzip-rust | 2.544 \[2.528, 2.560\] | 6.44 | 289 | 1.719 \[1.696, 1.742\] | ahead |
| Silesia 212 MB | 10 | upigz | 4.148 \[4.122, 4.175\] | 9.07 | 95 |  |  |
| Silesia 212 MB | 10 | rapidgzip | 3.315 \[3.289, 3.341\] | 6.57 | 306 | 1.251 \[1.225, 1.278\] | ahead |
| Silesia 212 MB | 10 | gzippy | 3.188 \[3.169, 3.206\] | 8.21 | 285 | 1.301 \[1.275, 1.328\] | ahead |
| Silesia 212 MB | 10 | rapidgzip-rust | 2.541 \[2.524, 2.558\] | 6.72 | 297 | 1.632 \[1.602, 1.663\] | ahead |
| Silesia 212 MB | 11 | upigz | 4.111 \[4.091, 4.130\] | 9.70 | 99 |  |  |
| Silesia 212 MB | 11 | rapidgzip | 3.373 \[3.354, 3.392\] | 7.02 | 318 | 1.219 \[1.199, 1.239\] | ahead |
| Silesia 212 MB | 11 | gzippy | 3.237 \[3.217, 3.257\] | 8.84 | 368 | 1.270 \[1.255, 1.286\] | ahead |
| Silesia 212 MB | 11 | rapidgzip-rust | 2.542 \[2.528, 2.557\] | 7.02 | 319 | 1.617 \[1.588, 1.647\] | ahead |
| Silesia 212 MB | 12 | upigz | 4.131 \[4.119, 4.143\] | 10.39 | 99 |  |  |
| Silesia 212 MB | 12 | rapidgzip | 3.303 \[3.278, 3.329\] | 7.34 | 329 | 1.251 \[1.234, 1.268\] | ahead |
| Silesia 212 MB | 12 | gzippy | 3.237 \[3.206, 3.269\] | 9.49 | 369 | 1.276 \[1.249, 1.304\] | ahead |
| Silesia 212 MB | 12 | rapidgzip-rust | 2.572 \[2.560, 2.585\] | 7.31 | 337 | 1.606 \[1.588, 1.624\] | ahead |
| Silesia 212 MB | 13 | upigz | 4.197 \[4.184, 4.211\] | 11.09 | 100 |  |  |
| Silesia 212 MB | 13 | rapidgzip | 3.338 \[3.295, 3.382\] | 7.90 | 338 | 1.258 \[1.220, 1.296\] | ahead |
| Silesia 212 MB | 13 | gzippy | 3.219 \[3.195, 3.243\] | 9.91 | 369 | 1.304 \[1.285, 1.323\] | ahead |
| Silesia 212 MB | 13 | rapidgzip-rust | 2.568 \[2.549, 2.587\] | 7.57 | 354 | 1.635 \[1.608, 1.661\] | ahead |
| Silesia 212 MB | 14 | upigz | 4.274 \[4.259, 4.290\] | 11.84 | 101 |  |  |
| Silesia 212 MB | 14 | rapidgzip | 3.317 \[3.267, 3.367\] | 8.29 | 351 | 1.289 \[1.250, 1.329\] | ahead |
| Silesia 212 MB | 14 | gzippy | 3.250 \[3.220, 3.280\] | 10.68 | 373 | 1.315 \[1.290, 1.341\] | ahead |
| Silesia 212 MB | 14 | rapidgzip-rust | 2.577 \[2.567, 2.587\] | 7.69 | 366 | 1.658 \[1.639, 1.678\] | ahead |
| Silesia 212 MB | 15 | upigz | 4.349 \[4.335, 4.363\] | 12.56 | 102 |  |  |
| Silesia 212 MB | 15 | rapidgzip | 3.251 \[3.207, 3.295\] | 8.53 | 355 | 1.338 \[1.302, 1.374\] | ahead |
| Silesia 212 MB | 15 | gzippy | 3.219 \[3.199, 3.239\] | 11.60 | 368 | 1.351 \[1.333, 1.370\] | ahead |
| Silesia 212 MB | 15 | rapidgzip-rust | 2.579 \[2.568, 2.590\] | 7.81 | 383 | 1.686 \[1.668, 1.705\] | ahead |
| Silesia 212 MB | 16 | upigz | 4.426 \[4.411, 4.441\] | 13.25 | 103 |  |  |
| Silesia 212 MB | 16 | gzippy | 3.235 \[3.219, 3.251\] | 12.14 | 374 | 1.368 \[1.351, 1.385\] | ahead |
| Silesia 212 MB | 16 | rapidgzip | 3.223 \[3.187, 3.259\] | 8.78 | 358 | 1.373 \[1.343, 1.405\] | ahead |
| Silesia 212 MB | 16 | rapidgzip-rust | 2.582 \[2.572, 2.592\] | 7.93 | 397 | 1.714 \[1.700, 1.728\] | ahead |
| Silesia 212 MB | 17 | upigz | 4.489 \[4.478, 4.500\] | 13.94 | 104 |  |  |
| Silesia 212 MB | 17 | gzippy | 3.256 \[3.234, 3.277\] | 12.75 | 381 | 1.379 \[1.358, 1.400\] | ahead |
| Silesia 212 MB | 17 | rapidgzip | 3.212 \[3.159, 3.265\] | 8.88 | 360 | 1.398 \[1.348, 1.450\] | ahead |
| Silesia 212 MB | 17 | rapidgzip-rust | 2.612 \[2.599, 2.626\] | 6.75 | 298 | 1.718 \[1.699, 1.737\] | ahead |
| Silesia 212 MB | 18 | upigz | 4.560 \[4.548, 4.573\] | 14.62 | 105 |  |  |
| Silesia 212 MB | 18 | gzippy | 3.328 \[3.302, 3.354\] | 13.48 | 378 | 1.370 \[1.350, 1.391\] | ahead |
| Silesia 212 MB | 18 | rapidgzip | 3.207 \[3.173, 3.241\] | 8.88 | 359 | 1.422 \[1.388, 1.456\] | ahead |
| Silesia 212 MB | 18 | rapidgzip-rust | 2.614 \[2.599, 2.629\] | 6.77 | 292 | 1.744 \[1.726, 1.763\] | ahead |
| Silesia 212 MB | 19 | upigz | 4.616 \[4.604, 4.628\] | 15.23 | 106 |  |  |
| Silesia 212 MB | 19 | rapidgzip | 3.505 \[3.471, 3.539\] | 10.32 | 360 | 1.317 \[1.294, 1.340\] | ahead |
| Silesia 212 MB | 19 | gzippy | 3.356 \[3.329, 3.383\] | 13.88 | 381 | 1.375 \[1.348, 1.403\] | ahead |
| Silesia 212 MB | 19 | rapidgzip-rust | 2.623 \[2.611, 2.635\] | 6.78 | 294 | 1.760 \[1.741, 1.778\] | ahead |
| Silesia 212 MB | 20 | upigz | 4.539 \[4.524, 4.554\] | 15.04 | 106 |  |  |
| Silesia 212 MB | 20 | rapidgzip | 3.524 \[3.467, 3.582\] | 10.37 | 359 | 1.288 \[1.244, 1.334\] | ahead |
| Silesia 212 MB | 20 | gzippy | 3.394 \[3.373, 3.415\] | 14.44 | 403 | 1.337 \[1.323, 1.352\] | ahead |
| Silesia 212 MB | 20 | rapidgzip-rust | 2.608 \[2.591, 2.624\] | 6.76 | 294 | 1.740 \[1.713, 1.769\] | ahead |

upigz against its own duplicate: Wikidata 268 MB 1.004 \[0.990, 1.019\]; Wikidata 1.34 GB 0.992 \[0.983, 1.001\]; Silesia 212 MB 1.001 \[0.994, 1.009\].

#### rapidgzip without --verify: not ranked

Its default skips the CRC-32, and it returned success with wrong bytes on damaged files, so it isn't a compatible competitor. It was timed in the same rounds as the CLI rows.

| File | Workers | Decoder | GB/s \[95%\] | CPUs | Peak MiB | upigz over it | Verdict on upigz |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Wikidata 268 MB | 1 | rapidgzip | 1.376 \[1.367, 1.385\] | 1.00 | 71 | 1.064 \[1.049, 1.079\] | ahead |
| Wikidata 268 MB | 2 | rapidgzip | 1.673 \[1.663, 1.683\] | 1.93 | 147 | 1.229 \[1.212, 1.245\] | ahead |
| Wikidata 268 MB | 3 | rapidgzip | 1.772 \[1.766, 1.778\] | 2.76 | 213 | 1.560 \[1.547, 1.572\] | ahead |
| Wikidata 268 MB | 4 | rapidgzip | 1.914 \[1.903, 1.924\] | 3.45 | 270 | 1.777 \[1.755, 1.799\] | ahead |
| Wikidata 268 MB | 5 | rapidgzip | 2.099 \[2.090, 2.108\] | 4.00 | 308 | 1.848 \[1.808, 1.889\] | ahead |
| Wikidata 268 MB | 6 | rapidgzip | 2.285 \[2.277, 2.293\] | 4.52 | 360 | 1.906 \[1.880, 1.933\] | ahead |
| Wikidata 268 MB | 7 | rapidgzip | 2.530 \[2.521, 2.538\] | 5.23 | 400 | 1.857 \[1.828, 1.885\] | ahead |
| Wikidata 268 MB | 8 | rapidgzip | 2.804 \[2.782, 2.826\] | 6.11 | 426 | 1.786 \[1.746, 1.827\] | ahead |
| Wikidata 268 MB | 9 | rapidgzip | 2.887 \[2.839, 2.936\] | 6.64 | 467 | 1.794 \[1.731, 1.858\] | ahead |
| Wikidata 268 MB | 10 | rapidgzip | 2.809 \[2.753, 2.866\] | 6.58 | 487 | 2.146 \[2.054, 2.241\] | ahead |
| Wikidata 268 MB | 11 | rapidgzip | 2.891 \[2.836, 2.947\] | 7.09 | 483 | 2.090 \[2.023, 2.160\] | ahead |
| Wikidata 268 MB | 12 | rapidgzip | 2.878 \[2.808, 2.950\] | 7.14 | 483 | 2.099 \[1.985, 2.219\] | ahead |
| Wikidata 268 MB | 13 | rapidgzip | 2.974 \[2.942, 3.006\] | 8.40 | 490 | 2.066 \[2.019, 2.115\] | ahead |
| Wikidata 268 MB | 14 | rapidgzip | 2.950 \[2.921, 2.979\] | 8.43 | 490 | 2.109 \[2.077, 2.141\] | ahead |
| Wikidata 268 MB | 15 | rapidgzip | 2.962 \[2.933, 2.991\] | 8.38 | 488 | 2.125 \[2.080, 2.172\] | ahead |
| Wikidata 268 MB | 16 | rapidgzip | 3.129 \[3.100, 3.158\] | 10.42 | 499 | 2.041 \[2.007, 2.075\] | ahead |
| Wikidata 268 MB | 17 | rapidgzip | 3.141 \[3.111, 3.171\] | 10.34 | 499 | 2.041 \[1.995, 2.088\] | ahead |
| Wikidata 268 MB | 18 | rapidgzip | 3.154 \[3.127, 3.181\] | 10.47 | 499 | 2.046 \[2.000, 2.093\] | ahead |
| Wikidata 268 MB | 19 | rapidgzip | 3.136 \[3.107, 3.165\] | 10.35 | 499 | 2.079 \[2.035, 2.123\] | ahead |
| Wikidata 268 MB | 20 | rapidgzip | 3.386 \[3.368, 3.405\] | 13.34 | 507 | 1.880 \[1.847, 1.914\] | ahead |
| Silesia 212 MB | 1 | rapidgzip | 0.997 \[0.992, 1.002\] | 1.00 | 54 | 0.914 \[0.903, 0.925\] | behind |
| Silesia 212 MB | 2 | rapidgzip | 1.406 \[1.400, 1.412\] | 1.94 | 87 | 0.816 \[0.805, 0.826\] | behind |
| Silesia 212 MB | 3 | rapidgzip | 1.802 \[1.787, 1.817\] | 2.80 | 112 | 0.821 \[0.809, 0.834\] | behind |
| Silesia 212 MB | 4 | rapidgzip | 2.142 \[2.135, 2.148\] | 3.60 | 140 | 0.847 \[0.841, 0.853\] | behind |
| Silesia 212 MB | 5 | rapidgzip | 2.361 \[2.350, 2.371\] | 4.25 | 160 | 0.881 \[0.872, 0.891\] | behind |
| Silesia 212 MB | 6 | rapidgzip | 2.637 \[2.629, 2.646\] | 4.67 | 179 | 0.886 \[0.880, 0.892\] | behind |
| Silesia 212 MB | 7 | rapidgzip | 2.801 \[2.790, 2.812\] | 5.05 | 186 | 0.905 \[0.900, 0.910\] | behind |
| Silesia 212 MB | 8 | rapidgzip | 3.097 \[3.064, 3.131\] | 5.86 | 204 | 0.879 \[0.862, 0.898\] | behind |
| Silesia 212 MB | 9 | rapidgzip | 3.031 \[3.006, 3.057\] | 5.99 | 233 | 0.956 \[0.943, 0.969\] | unresolved |
| Silesia 212 MB | 10 | rapidgzip | 3.056 \[3.032, 3.080\] | 6.17 | 248 | 0.914 \[0.895, 0.932\] | behind |
| Silesia 212 MB | 11 | rapidgzip | 3.112 \[3.083, 3.141\] | 6.48 | 252 | 0.897 \[0.884, 0.910\] | behind |
| Silesia 212 MB | 12 | rapidgzip | 3.047 \[3.010, 3.085\] | 6.75 | 263 | 0.920 \[0.902, 0.937\] | behind |
| Silesia 212 MB | 13 | rapidgzip | 3.042 \[3.011, 3.073\] | 7.18 | 275 | 0.927 \[0.909, 0.946\] | behind |
| Silesia 212 MB | 14 | rapidgzip | 2.968 \[2.914, 3.023\] | 7.45 | 281 | 0.962 \[0.933, 0.993\] | unresolved |
| Silesia 212 MB | 15 | rapidgzip | 2.906 \[2.863, 2.951\] | 7.60 | 288 | 0.990 \[0.962, 1.020\] | level |
| Silesia 212 MB | 16 | rapidgzip | 2.883 \[2.843, 2.924\] | 7.92 | 291 | 1.012 \[0.988, 1.037\] | level |
| Silesia 212 MB | 17 | rapidgzip | 2.879 \[2.838, 2.920\] | 7.94 | 292 | 1.021 \[0.996, 1.046\] | level |
| Silesia 212 MB | 18 | rapidgzip | 2.889 \[2.856, 2.922\] | 7.99 | 293 | 1.032 \[1.010, 1.055\] | unresolved |
| Silesia 212 MB | 19 | rapidgzip | 3.080 \[3.048, 3.113\] | 9.11 | 296 | 0.971 \[0.955, 0.988\] | level |
| Silesia 212 MB | 20 | rapidgzip | 3.060 \[3.021, 3.100\] | 9.03 | 294 | 0.969 \[0.946, 0.992\] | unresolved |
| Wikidata 1.34 GB | 1 | rapidgzip | 1.545 \[1.542, 1.548\] | 1.00 | 79 | 1.007 \[1.003, 1.011\] | level |
| Wikidata 1.34 GB | 2 | rapidgzip | 1.987 \[1.982, 1.991\] | 1.98 | 184 | 1.166 \[1.149, 1.184\] | ahead |
| Wikidata 1.34 GB | 3 | rapidgzip | 2.005 \[2.000, 2.011\] | 2.93 | 265 | 1.524 \[1.515, 1.533\] | ahead |
| Wikidata 1.34 GB | 4 | rapidgzip | 2.243 \[2.239, 2.247\] | 3.84 | 350 | 1.696 \[1.688, 1.705\] | ahead |
| Wikidata 1.34 GB | 5 | rapidgzip | 2.579 \[2.572, 2.587\] | 4.72 | 430 | 1.727 \[1.716, 1.738\] | ahead |
| Wikidata 1.34 GB | 6 | rapidgzip | 2.920 \[2.914, 2.927\] | 5.54 | 504 | 1.741 \[1.733, 1.749\] | ahead |
| Wikidata 1.34 GB | 7 | rapidgzip | 3.262 \[3.243, 3.281\] | 6.32 | 597 | 1.720 \[1.704, 1.736\] | ahead |
| Wikidata 1.34 GB | 8 | rapidgzip | 3.559 \[3.545, 3.574\] | 7.09 | 710 | 1.713 \[1.700, 1.725\] | ahead |
| Wikidata 1.34 GB | 9 | rapidgzip | 3.874 \[3.855, 3.894\] | 7.97 | 874 | 1.656 \[1.626, 1.687\] | ahead |
| Wikidata 1.34 GB | 10 | rapidgzip | 4.038 \[3.993, 4.083\] | 8.92 | 1,002 | 1.680 \[1.632, 1.730\] | ahead |
| Wikidata 1.34 GB | 11 | rapidgzip | 3.994 \[3.971, 4.017\] | 9.72 | 1,114 | 1.710 \[1.681, 1.739\] | ahead |
| Wikidata 1.34 GB | 12 | rapidgzip | 3.999 \[3.978, 4.019\] | 10.55 | 1,257 | 1.735 \[1.718, 1.752\] | ahead |
| Wikidata 1.34 GB | 13 | rapidgzip | 4.029 \[4.014, 4.045\] | 11.40 | 1,279 | 1.757 \[1.744, 1.770\] | ahead |
| Wikidata 1.34 GB | 14 | rapidgzip | 4.037 \[4.012, 4.062\] | 12.15 | 1,338 | 1.776 \[1.752, 1.799\] | ahead |
| Wikidata 1.34 GB | 15 | rapidgzip | 4.049 \[4.028, 4.070\] | 12.89 | 1,498 | 1.802 \[1.770, 1.835\] | ahead |
| Wikidata 1.34 GB | 16 | rapidgzip | 4.125 \[4.109, 4.141\] | 13.92 | 1,563 | 1.796 \[1.779, 1.813\] | ahead |
| Wikidata 1.34 GB | 17 | rapidgzip | 4.144 \[4.123, 4.165\] | 14.62 | 1,719 | 1.806 \[1.785, 1.828\] | ahead |
| Wikidata 1.34 GB | 18 | rapidgzip | 4.178 \[4.163, 4.194\] | 15.40 | 1,862 | 1.819 \[1.799, 1.838\] | ahead |
| Wikidata 1.34 GB | 19 | rapidgzip | 4.169 \[4.153, 4.184\] | 16.32 | 1,974 | 1.831 \[1.815, 1.847\] | ahead |
| Wikidata 1.34 GB | 20 | rapidgzip | 4.182 \[4.169, 4.195\] | 17.30 | 2,109 | 1.767 \[1.751, 1.783\] | ahead |

**upigz 0.1.0, 30 December 2026: a separate run**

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

A decoder is missing from a contract when it has no such command or call. All three files are `gzip -6`. The 1.34 GB file was timed only with five of the rivals.

- **Requested workers aren't CPUs used.** gzippy decoded both Wikidata files on one CPU when given up to 5 workers. riptide used about two for 1 worker. The full table has each figure.
- **Every program was built for x86-64-v3** from unmodified source. That helps upigz more than the decoders that choose their fastest code at run time. upigz's PyPI wheels aren't built that way.
- **The control:** upigz also ran twice in every round. In all nine file and contract pairs, its two copies agreed to within 5%.
- **The method** was [registered](<https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-31-compete-0.1.5/registration.md>) and reviewed before the run. The [inventory](<https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-30-compete-0.1.0/inventory.md>) says what was left out, and what each decoder does with a damaged file.

| Decoder | Version | On one ordinary member |
| --- | --- | --- |
| upigz | 0.1.5 | parallel |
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

Test [**1 worker****0/9 highest**31/82 matched wins](<#vm-1>) [**4 workers****7/9 highest**30/33 matched wins](<#vm-4>)

CLI end-to-end

Wikidata 268 MB [**−38%****\#6 / 14***vs* gzippy](<#vm-1-cli-wd-256>) [**\+57%****\#1 / 6***vs* rapidgzip-rust](<#vm-4-cli-wd-256>)

Wikidata 1.34 GB [**−40%****\#6 / 13***vs* gzippy](<#vm-1-cli-wd-race>) [**\+53%****\#1 / 6***vs* rapidgzip-rust](<#vm-4-cli-wd-race>)

Silesia 212 MB [**−43%****\#7 / 14***vs* gzippy](<#vm-1-cli-silesia>) [**−14%****\#3 / 6***vs* rapidgzip](<#vm-4-cli-silesia>)

Fresh whole output

Wikidata 268 MB ✓ [**−31%****\#5 / 10***vs* libdeflate](<#vm-1-fresh-wd-256>) [**\+63%****\#1 / 4***vs* rapidgzip-rust](<#vm-4-fresh-wd-256>)

Wikidata 1.34 GB [**−26%****\#6 / 9***vs* libdeflate](<#vm-1-fresh-wd-race>) [**\+68%****\#1 / 4***vs* rapidgzip-rust](<#vm-4-fresh-wd-race>)

Silesia 212 MB [**−38%****\#9 / 10***vs* libdeflate](<#vm-1-fresh-silesia>) [**\+12%****\#1 / 4***vs* rapidgzip](<#vm-4-fresh-silesia>)

Bounded streaming

Wikidata 268 MB [**−37%****\#7 / 7***vs* gzippy](<#vm-1-stream-wd-256>) [**\+68%****\#1 / 4***vs* rapidgzip-rust](<#vm-4-stream-wd-256>)

Wikidata 1.34 GB [**−36%****\#7 / 7***vs* ISA-L](<#vm-1-stream-wd-race>) [**\+69%****\#1 / 4***vs* rapidgzip-rust](<#vm-4-stream-wd-race>)

Silesia 212 MB [**−44%****\#7 / 7***vs* ISA-L](<#vm-1-stream-silesia>) [**−1%****\#2 / 4***vs* rapidgzip](<#vm-4-stream-silesia>)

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
