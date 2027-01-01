# Source and measurement index

Release control [`8e0b991`](https://github.com/lmmx/upigz/commit/8e0b991e24758fcd5c908270e6d4a004c84fb09d), src `297929210319aeb2d6a4fe4e47e8048b3249a6d7`. Use the original commits as comparison points. Several are deliberately incompatible with adoption. [Start with the decision record](HANDOFF.md).

| Arm | Change being measured | Forecast | Source | Exact src tree | Full comparison |
|---|---|---|---|---|---|
| C1 | compound table | [`cb33a69`](https://github.com/lmmx/upigz/commit/cb33a69c90217e61dc88985c583a694ef16d5d90) | [`9490d5d`](https://github.com/lmmx/upigz/commit/9490d5dc2a899642f71b67ceea654e5a84e60893) | `58b5eeee7977aeaf8879153d8fe43a1d32b18665` | [C1](README.md) |
| C2 | bounded staging on C1 | [`6c757e1`](https://github.com/lmmx/upigz/commit/6c757e13e3fdb7febd679a79054c633142da5021) | [`49337b3`](https://github.com/lmmx/upigz/commit/49337b314206d7742793777f6017d510afd41d8d) | `4513753479f1be52e1821e55f693228328b30d2a` | [C2](C2.md) |
| R1 | replay alone | [`cd63f68`](https://github.com/lmmx/upigz/commit/cd63f6888897f780d3c4f36dadc807446f3cca82) | [`75d97a6`](https://github.com/lmmx/upigz/commit/75d97a66e29b4632374cdddff48757bc9ce7d06f) | `0e66e0f070830fcd04136886efa68e5a36101cbf` | [C3](C3.md) |
| C3 | replay on C2 | [`cd63f68`](https://github.com/lmmx/upigz/commit/cd63f6888897f780d3c4f36dadc807446f3cca82) | [`b4faa65`](https://github.com/lmmx/upigz/commit/b4faa651ecadacb399e7d76c57eff99a13559d89) | `c51bb54ee7bd42d262b9a0a7a460865558a785cb` | [C3](C3.md) |
| C4 | provisional replay copies | [`cab5643`](https://github.com/lmmx/upigz/commit/cab564367c09cdfc70aacb42ed81aa45091e1fa8) | [`4690d44`](https://github.com/lmmx/upigz/commit/4690d44f0b30de311bc9db26f710f78912042d50) | `6ee6b1ff3c5d90713bd41cfca9dcec69d9d7e7c0` | [C4](C4.md) |
| C5 | single history position | [`12dbd34`](https://github.com/lmmx/upigz/commit/12dbd34ad26b18acefd645a1b05eb7908d4e6f9c) | [`31ac3e9`](https://github.com/lmmx/upigz/commit/31ac3e96c8578eefe01637b0840b4a830b765129) | `18fb8354f7b07ea912bfd398b8af471019020f56` | [C5](C5.md) |
| C6 | shorter symbolic copy | [`49c24f7`](https://github.com/lmmx/upigz/commit/49c24f7d2f051cd05f1506f3a9fa5b334b6a1cd3) | [`55c5a6c`](https://github.com/lmmx/upigz/commit/55c5a6ce0868abca2f30072627ac72282282f264) | `311957818a9b7cbcf045efafeb5443a33aca6d13` | [C6](C6.md) |
| C6R | same copy schedule in the existing loop | [`4303395`](https://github.com/lmmx/upigz/commit/4303395d95bf86ed4ac56e56f71da32bc300d682) | [`170106f`](https://github.com/lmmx/upigz/commit/170106f7514b9c5b35db58d6e033f4ab1c9aa115) | `46c8e975b60ddcfa74b55d2618bf1ca47979114f` | [C6](C6.md) |
| F1 | wake relay alone | [`d8a49ba`](https://github.com/lmmx/upigz/commit/d8a49ba7f9832f821587987c3c7c8446cae8214b) | [`667d180`](https://github.com/lmmx/upigz/commit/667d18058cde9f91f6a16d79b06dbde756172d00) | `6d9692f4d313141aad48eec215ba280bb10b8f91` | [C7](C7.md) |
| C7 | wake relay on C3 | [`d8a49ba`](https://github.com/lmmx/upigz/commit/d8a49ba7f9832f821587987c3c7c8446cae8214b) | [`2b866c2`](https://github.com/lmmx/upigz/commit/2b866c2218a323d98a98191bad941abd50651671) | `0efaa44a414546c32980a6287dd542c781659517` | [C7](C7.md) |
| S1 | release turns with staging alone | [`35c7375`](https://github.com/lmmx/upigz/commit/35c73751e2a3c5ecc3469bc640032e13a58ea79e) | [`8bfbe67`](https://github.com/lmmx/upigz/commit/8bfbe671b5101ebe9e6b27f0498216656c6392b4) | `2007426531046da4d7f1791bf06f5444fe202e1b` | [C8](C8.md) |
| C8 | release turns with staging on replay | [`35c7375`](https://github.com/lmmx/upigz/commit/35c73751e2a3c5ecc3469bc640032e13a58ea79e) | [`1f1d916`](https://github.com/lmmx/upigz/commit/1f1d9166609471bdb29802d959895e801dbdd553) | `c1cd2d3a859677f8ea982ce49a71d5ed61e2e63b` | [C8](C8.md) |
| F2 | dispatch preference alone | [`6b5a2c4`](https://github.com/lmmx/upigz/commit/6b5a2c4a6668fcb717b2570eea660dc29ef4acc9) | [`26817eb`](https://github.com/lmmx/upigz/commit/26817ebcb180afd7a26b422645d0fa843c47c5c2) | `26882b60135958909479e3045fa113ad7a48191a` | [C9](C9.md) |
| R9 | dispatch preference on replay | [`6b5a2c4`](https://github.com/lmmx/upigz/commit/6b5a2c4a6668fcb717b2570eea660dc29ef4acc9) | [`42e4046`](https://github.com/lmmx/upigz/commit/42e404684c64bea325d7670a818d38b47cfe58f6) | `ec52fa5d829a7568ecc0248e7fd9660ccb2e6cc0` | [C9](C9.md) |
| C9 | dispatch preference on C8 | [`6b5a2c4`](https://github.com/lmmx/upigz/commit/6b5a2c4a6668fcb717b2570eea660dc29ef4acc9) | [`e87869b`](https://github.com/lmmx/upigz/commit/e87869b8896049066a0ef73a499049f1a3152b1a) | `ae44258a6a077e63dee1966ab3d44a7fa0b1d7d3` | [C9](C9.md) |
| S10 | third-symbol split alone | [`c424ff5`](https://github.com/lmmx/upigz/commit/c424ff515e1521680f0955d63bf3e7e278bb995d) | [`102fdfa`](https://github.com/lmmx/upigz/commit/102fdfa5924e461dd2869d29d8f2e289d9157dbc) | `1f844d0f7f52aaa46accab34f7ad8337c2a51e55` | [C10](C10.md) |
| C10 | third-symbol split with replay | [`c424ff5`](https://github.com/lmmx/upigz/commit/c424ff515e1521680f0955d63bf3e7e278bb995d) | [`36e7e20`](https://github.com/lmmx/upigz/commit/36e7e204a19835ee06dbaab2c47b933636582dea) | `4e7351fb0a39530302536702166b12eb936b87b9` | [C10](C10.md) |
| S11 | interior grouping alone | [`a069261`](https://github.com/lmmx/upigz/commit/a069261a44531be79532d7b9bfd1236725d9323e) | [`d34f7ab`](https://github.com/lmmx/upigz/commit/d34f7ab2417a0bcb5dc1a960e92e810c333bb928) | `32f75838285dd2ae2ec19d7cb2ba4f27e0f19be2` | [C11](C11.md) |
| C11 | interior grouping with replay | [`a069261`](https://github.com/lmmx/upigz/commit/a069261a44531be79532d7b9bfd1236725d9323e) | [`a155e34`](https://github.com/lmmx/upigz/commit/a155e346dce89fd49792d500f8b85d3804f3d1bd) | `1a0aa4536ab24ee63275bae9735e7aeeef06ed9a` | [C11](C11.md) |
| S12 | single literal decision on S1 | [`04a9c72`](https://github.com/lmmx/upigz/commit/04a9c7231cc3ed7aeacdabeb9e5298e3d1795c9b) | [`6e47920`](https://github.com/lmmx/upigz/commit/6e479204603fab03bf8cf5a3c3fe95e62b27516d) | `fba8e9a1e5ff25961281d5e0b287c38c062018cb` | [C12](C12.md) |
| C12 | single literal decision with replay | [`04a9c72`](https://github.com/lmmx/upigz/commit/04a9c7231cc3ed7aeacdabeb9e5298e3d1795c9b) | [`13680c1`](https://github.com/lmmx/upigz/commit/13680c13607db30fbc3d9358b36a1227b430d5a3) | `a7958096209d220f3665b1ba4c2997d96325b318` | [C12](C12.md) |
| S13 | selected length and distance prefixes on S1 | [`7ac1add`](https://github.com/lmmx/upigz/commit/7ac1add997360d2c4c3611dd5e361cc6dbd4c85d) | [`e09a139`](https://github.com/lmmx/upigz/commit/e09a1392f4ab1f234c58c75226d20c3ee558a069) | `a4a9264267c25cb6172e3706e1f6f9108d926462` | [C13](C13.md) |
| C13 | selected length and distance prefixes with replay | [`7ac1add`](https://github.com/lmmx/upigz/commit/7ac1add997360d2c4c3611dd5e361cc6dbd4c85d) | [`d377d81`](https://github.com/lmmx/upigz/commit/d377d81be5cf76da9ca9cb3a50522ec640597148) | `fcc729d3eb9de6e5edfd12d060ae63661d4ccff0` | [C13](C13.md) |

## Same-run contrasts

Each row uses one shuffled, mirrored comparison. Ratios below one favor the numerator. D and J are the two binary layouts. The arrows mark paired 95% intervals wholly below or above parity, without multiplicity adjustment. No arrow means the interval includes one. The center is the geometric mean of two measurements of the same release executable. Untimed outputs were compared to the reference before each trial. The detailed per-cell tables include CPU, peak memory, faults and the process clock. Treat these as guest observations.

### Elapsed time

| Run | Pairs | Comparison | WD stream 16 | WD fresh 20 | Silesia stream 16 | Silesia fresh 20 |
|---|---:|---|---:|---:|---:|---:|
| [c1-grid](data/c1-grid.jsonl.gz) | 4 | C1 / #100 | 1.030 / 1.050 | 0.985 / 0.961 | 1.040 / 1.045 | 1.043 / 1.087↑ |
| [c2-grid](data/c2-grid.jsonl.gz) | 4 | C2 / #100 | 0.939 / 0.945 | 0.893 / 0.944 | 0.993 / 0.945↓ | 0.969 / 0.967 |
| [c2-grid](data/c2-grid.jsonl.gz) | 4 | C2 / C1 | 0.914↓ / 0.945 | 0.949 / 0.925 | 0.939 / 0.933 | 0.912↓ / 0.950 |
| [c2-confirm](data/c2-confirm.jsonl.gz) | 12 | C2 / center | 0.966 / 0.955 | 0.955 / 0.923↓ | 0.951↓ / 0.947↓ | 0.962 / 0.974 |
| [c3-grid](data/c3-grid.jsonl.gz) | 4 | R1 / #100 | 1.095 / 0.991 | 0.939↓ / 0.941 | 0.862↓ / 0.958 | 1.000 / 0.946 |
| [c3-grid](data/c3-grid.jsonl.gz) | 4 | C3 / #100 | 0.892 / 0.938 | 0.888↓ / 0.902 | 0.891 / 0.902↓ | 0.978 / 0.935 |
| [c3-grid](data/c3-grid.jsonl.gz) | 4 | C3 / C2 | 0.941 / 0.996 | 0.963 / 1.053 | 0.994 / 1.013 | 1.005 / 0.930 |
| [c3-confirm](data/c3-confirm.jsonl.gz) | 16 | C3 / center | 0.889↓ / 0.863↓ | 0.939 / 0.940 | 0.960 / 0.942↓ | 0.957↓ / 0.921↓ |
| [c3-confirm](data/c3-confirm.jsonl.gz) | 16 | C3 / C2 | 0.964↓ / 0.937↓ | 1.008 / 0.971 | 1.002 / 0.944↓ | 0.995 / 0.976 |
| [c4-grid](data/c4-grid.jsonl.gz) | 4 | C4 / #100 | 0.856 / 0.897↓ | 0.978 / 0.988 | 0.954 / 0.869↓ | 1.025 / 1.007 |
| [c4-grid](data/c4-grid.jsonl.gz) | 4 | C4 / C3 | 1.035 / 0.843 | 1.046 / 1.131↑ | 1.038 / 1.028 | 1.067 / 1.028 |
| [c5-grid](data/c5-grid.jsonl.gz) | 4 | C5 / #100 | 0.848↓ / 0.844 | 1.073 / 0.963 | 0.913 / 0.876↓ | 0.949 / 0.952 |
| [c5-grid](data/c5-grid.jsonl.gz) | 4 | C5 / C3 | 0.959 / 1.008 | 1.119 / 0.962 | 1.018 / 0.987 | 0.956 / 1.048 |
| [c6-grid](data/c6-grid.jsonl.gz) | 4 | C6 / #100 | 1.032 / 0.915 | 1.053 / 1.072 | 0.991 / 0.940 | 1.049 / 0.983 |
| [c6-grid](data/c6-grid.jsonl.gz) | 4 | C6 / C3 | 1.148 / 1.007 | 1.038 / 1.129 | 1.050 / 1.049 | 1.167↑ / 0.983 |
| [c6-grid](data/c6-grid.jsonl.gz) | 4 | C6R / #100 | 0.873 / 0.888 | 0.946 / 0.970 | 0.882↓ / 0.863 | 0.884↓ / 0.944 |
| [c6-grid](data/c6-grid.jsonl.gz) | 4 | C6R / C3 | 0.972 / 0.978 | 0.932 / 1.021 | 0.935 / 0.963 | 0.983 / 0.945 |
| [c6-confirm](data/c6-confirm.jsonl.gz) | 12 | C6R / center | 0.928 / 0.875↓ | 0.954 / 0.944↓ | 0.937↓ / 0.882↓ | 0.947↓ / 0.977 |
| [c6-confirm](data/c6-confirm.jsonl.gz) | 12 | C6R / C3 | 1.012 / 0.981 | 1.033 / 1.017 | 1.007 / 0.966↓ | 0.964 / 1.035 |
| [c7-grid](data/c7-grid.jsonl.gz) | 4 | F1 / #100 | 0.958 / 1.028 | 1.118 / 1.013 | 0.978 / 0.992 | 0.954 / 0.916 |
| [c7-grid](data/c7-grid.jsonl.gz) | 4 | C7 / #100 | 0.924 / 0.925 | 0.874↓ / 0.822↓ | 0.931 / 0.973 | 0.912 / 0.831↓ |
| [c7-grid](data/c7-grid.jsonl.gz) | 4 | C7 / C3 | 1.029 / 1.039 | 0.902 / 0.894 | 0.948 / 1.086 | 1.017 / 0.964 |
| [c7-confirm](data/c7-confirm.jsonl.gz) | 12 | C7 / center | 0.901↓ / 0.932 | 0.891↓ / 0.891↓ | 0.960 / 0.911↓ | 0.910↓ / 0.877↓ |
| [c7-confirm](data/c7-confirm.jsonl.gz) | 12 | C7 / C3 | 1.013 / 1.036 | 0.994 / 0.992 | 0.965 / 0.984 | 0.959 / 0.952 |
| [c8-grid](data/c8-grid.jsonl.gz) | 4 | S1 / #100 | 1.042 / 0.970 | 0.996 / 1.011 | 0.928 / 0.956 | 0.969 / 0.884 |
| [c8-grid](data/c8-grid.jsonl.gz) | 4 | C8 / #100 | 0.905 / 0.887 | 0.941 / 0.997 | 0.857 / 0.912↓ | 0.937 / 0.929 |
| [c8-grid](data/c8-grid.jsonl.gz) | 4 | C8 / R1 | 0.942 / 0.892 | 1.027 / 1.039 | 0.901↓ / 0.966 | 1.076↑ / 1.074 |
| [c8-grid](data/c8-grid.jsonl.gz) | 4 | C8 / S1 | 0.869 / 0.915 | 0.945 / 0.986 | 0.923 / 0.953 | 0.967 / 1.051 |
| [c8-confirm](data/c8-confirm.jsonl.gz) | 12 | C8 / center | 0.940↓ / 0.909↓ | 0.986 / 0.910↓ | 0.964 / 0.908↓ | 0.951↓ / 0.941 |
| [c8-confirm](data/c8-confirm.jsonl.gz) | 12 | C8 / R1 | 0.978 / 0.963 | 0.991 / 0.902↓ | 1.006 / 0.933↓ | 0.961 / 0.977 |
| [c8-confirm](data/c8-confirm.jsonl.gz) | 12 | C8 / S1 | 0.986 / 0.938↓ | 1.019 / 0.925 | 0.964 / 0.951↓ | 0.974 / 0.962 |
| [c9-grid](data/c9-grid.jsonl.gz) | 4 | F2 / #100 | 1.034 / 0.955 | 1.206 / 1.062 | 0.972 / 1.074↑ | 1.008 / 1.015 |
| [c9-grid](data/c9-grid.jsonl.gz) | 4 | R9 / #100 | 0.937 / 0.960 | 1.006 / 0.942↓ | 1.000 / 1.014 | 0.942 / 0.971 |
| [c9-grid](data/c9-grid.jsonl.gz) | 4 | R9 / R1 | 0.991 / 0.988 | 1.054 / 0.949 | 1.015 / 1.038 | 0.993 / 0.951 |
| [c9-grid](data/c9-grid.jsonl.gz) | 4 | C9 / #100 | 0.952 / 0.877 | 0.956 / 0.946↓ | 0.945 / 1.028 | 0.870↓ / 1.028 |
| [c9-grid](data/c9-grid.jsonl.gz) | 4 | C9 / C8 | 0.965 / 0.961 | 0.966 / 1.054 | 1.023 / 1.062 | 0.963↓ / 1.047 |
| [c10-grid](data/c10-grid.jsonl.gz) | 4 | S10 / #100 | 1.111 / 1.040 | 0.822 / 1.040 | 1.046 / 1.040 | 0.891 / 1.011 |
| [c10-grid](data/c10-grid.jsonl.gz) | 4 | S10 / S1 | 1.198↑ / 0.970 | 1.055 / 1.115↑ | 1.039 / 1.002 | 1.013 / 1.056 |
| [c10-grid](data/c10-grid.jsonl.gz) | 4 | C10 / #100 | 1.021 / 0.982 | 0.849 / 0.980 | 0.996 / 1.020 | 0.930 / 0.974 |
| [c10-grid](data/c10-grid.jsonl.gz) | 4 | C10 / C8 | 1.097↑ / 1.093↑ | 1.024 / 1.040↑ | 0.955 / 1.066 | 1.096 / 1.065 |
| [c11-grid](data/c11-grid.jsonl.gz) | 4 | S11 / #100 | 1.021 / 0.932 | 0.959 / 1.022 | 1.014 / 0.946 | 0.982 / 0.997 |
| [c11-grid](data/c11-grid.jsonl.gz) | 4 | S11 / S1 | 0.923 / 0.876 | 0.978 / 1.015 | 0.963 / 0.972 | 0.974 / 1.040 |
| [c11-grid](data/c11-grid.jsonl.gz) | 4 | C11 / #100 | 1.006 / 0.943 | 0.884 / 0.954 | 0.996 / 0.954↓ | 0.955 / 0.990 |
| [c11-grid](data/c11-grid.jsonl.gz) | 4 | C11 / C8 | 0.957 / 1.025 | 0.999 / 1.010 | 1.049 / 1.047 | 0.986 / 1.004 |
| [c8-targets](data/c8-targets.jsonl.gz) | 24 | R1 / center | 0.991 / 0.927↓ | 0.973↓ / 0.960 | 1.001 / 0.962 | 0.940↓ / 0.986 |
| [c8-targets](data/c8-targets.jsonl.gz) | 24 | S1 / center | 0.994 / 0.955↓ | 1.001 / 0.982 | 1.010 / 0.971 | 0.983 / 0.962 |
| [c8-targets](data/c8-targets.jsonl.gz) | 24 | C8 / center | 0.932↓ / 0.905↓ | 1.011 / 0.907↓ | 0.987 / 0.919↓ | 0.932↓ / 0.974 |
| [c8-targets](data/c8-targets.jsonl.gz) | 24 | C8 / R1 | 0.941 / 0.976 | 1.039 / 0.944 | 0.986 / 0.955 | 0.991 / 0.988 |
| [c8-targets](data/c8-targets.jsonl.gz) | 24 | C8 / S1 | 0.938↓ / 0.947↓ | 1.010 / 0.923↓ | 0.978 / 0.946↓ | 0.948↓ / 1.013 |
| [c12-grid](data/c12-grid.jsonl.gz) | 4 | S12 / #100 | 1.065 / 1.002 | 1.054 / 1.038 | 1.077 / 1.000 | 1.011 / 1.009 |
| [c12-grid](data/c12-grid.jsonl.gz) | 4 | S12 / S1 | 1.064 / 1.137 | 1.112 / 1.090 | 1.042 / 1.079 | 1.139↑ / 1.049 |
| [c12-grid](data/c12-grid.jsonl.gz) | 4 | C12 / #100 | 0.998 / 0.937 | 1.050 / 0.984 | 1.031 / 0.970 | 0.888 / 0.981 |
| [c12-grid](data/c12-grid.jsonl.gz) | 4 | C12 / C8 | 1.087 / 0.986 | 1.073 / 1.036 | 1.104↑ / 1.041 | 1.026 / 1.038 |
| [c13-grid](data/c13-grid.jsonl.gz) | 4 | S13 / #100 | 1.113 / 0.901 | 0.928 / 0.925 | 0.984 / 1.010 | 1.095 / 1.012 |
| [c13-grid](data/c13-grid.jsonl.gz) | 4 | S13 / S1 | 1.137↑ / 0.845 | 0.966 / 1.045↑ | 0.981 / 1.057 | 1.109 / 1.026 |
| [c13-grid](data/c13-grid.jsonl.gz) | 4 | C13 / #100 | 1.059 / 0.843 | 0.990 / 0.874 | 0.907 / 0.924↓ | 1.089 / 0.851↓ |
| [c13-grid](data/c13-grid.jsonl.gz) | 4 | C13 / C8 | 1.104 / 1.026 | 1.001 / 0.857 | 0.964 / 0.984 | 1.096 / 0.975 |

### CPU time

| Run | Pairs | Comparison | WD stream 16 | WD fresh 20 | Silesia stream 16 | Silesia fresh 20 |
|---|---:|---|---:|---:|---:|---:|
| [c1-grid](data/c1-grid.jsonl.gz) | 4 | C1 / #100 | 1.034 / 1.029 | 0.964 / 0.948 | 1.034 / 1.040 | 1.038 / 1.069 |
| [c2-grid](data/c2-grid.jsonl.gz) | 4 | C2 / #100 | 0.943 / 0.933 | 0.894 / 0.939 | 0.979 / 0.944↓ | 0.973 / 0.965 |
| [c2-grid](data/c2-grid.jsonl.gz) | 4 | C2 / C1 | 0.919↓ / 0.929 | 0.952 / 0.924 | 0.927 / 0.933 | 0.901↓ / 0.965 |
| [c2-confirm](data/c2-confirm.jsonl.gz) | 12 | C2 / center | 0.951↓ / 0.949↓ | 0.938↓ / 0.931↓ | 0.959↓ / 0.941↓ | 0.952↓ / 0.965 |
| [c3-grid](data/c3-grid.jsonl.gz) | 4 | R1 / #100 | 1.098 / 0.954 | 0.938↓ / 0.911 | 0.866↓ / 0.946 | 1.016 / 0.931 |
| [c3-grid](data/c3-grid.jsonl.gz) | 4 | C3 / #100 | 0.891 / 0.866 | 0.907↓ / 0.878 | 0.900 / 0.896↓ | 0.964 / 0.929 |
| [c3-grid](data/c3-grid.jsonl.gz) | 4 | C3 / C2 | 0.952 / 0.942 | 0.944 / 1.038 | 1.013 / 1.002 | 0.980 / 0.923 |
| [c3-confirm](data/c3-confirm.jsonl.gz) | 16 | C3 / center | 0.871↓ / 0.857↓ | 0.938 / 0.925↓ | 0.949↓ / 0.927↓ | 0.941↓ / 0.908↓ |
| [c3-confirm](data/c3-confirm.jsonl.gz) | 16 | C3 / C2 | 0.938↓ / 0.935↓ | 1.007 / 0.962 | 0.996 / 0.939↓ | 0.981 / 0.959↓ |
| [c4-grid](data/c4-grid.jsonl.gz) | 4 | C4 / #100 | 0.865 / 0.911↓ | 0.963 / 0.954 | 0.953 / 0.865↓ | 1.031 / 1.000 |
| [c4-grid](data/c4-grid.jsonl.gz) | 4 | C4 / C3 | 1.046 / 0.849 | 1.038 / 1.136↑ | 1.047 / 1.021 | 1.088 / 1.035 |
| [c5-grid](data/c5-grid.jsonl.gz) | 4 | C5 / #100 | 0.847↓ / 0.843 | 1.057 / 0.947 | 0.917 / 0.857↓ | 0.965 / 0.942 |
| [c5-grid](data/c5-grid.jsonl.gz) | 4 | C5 / C3 | 0.957 / 1.031 | 1.140 / 0.964 | 1.018 / 0.993 | 0.973 / 1.057 |
| [c6-grid](data/c6-grid.jsonl.gz) | 4 | C6 / #100 | 0.983 / 0.942 | 1.029↑ / 1.073 | 0.998 / 0.942 | 1.061 / 0.999 |
| [c6-grid](data/c6-grid.jsonl.gz) | 4 | C6 / C3 | 1.173 / 1.045 | 1.027 / 1.155↑ | 1.052 / 1.069 | 1.150↑ / 0.991 |
| [c6-grid](data/c6-grid.jsonl.gz) | 4 | C6R / #100 | 0.858 / 0.880 | 0.923 / 0.973 | 0.893 / 0.870 | 0.890↓ / 0.927 |
| [c6-grid](data/c6-grid.jsonl.gz) | 4 | C6R / C3 | 1.024 / 0.976 | 0.921 / 1.047 | 0.941 / 0.987 | 0.964 / 0.919 |
| [c6-confirm](data/c6-confirm.jsonl.gz) | 12 | C6R / center | 0.907↓ / 0.871↓ | 0.947 / 0.927↓ | 0.930↓ / 0.879↓ | 0.938↓ / 0.966 |
| [c6-confirm](data/c6-confirm.jsonl.gz) | 12 | C6R / C3 | 1.004 / 1.001 | 1.022 / 1.011 | 1.015 / 0.965↓ | 0.963 / 1.034 |
| [c7-grid](data/c7-grid.jsonl.gz) | 4 | F1 / #100 | 0.948 / 1.022 | 1.125 / 1.055 | 0.986 / 0.985 | 1.016 / 0.972 |
| [c7-grid](data/c7-grid.jsonl.gz) | 4 | C7 / #100 | 0.887↓ / 0.934 | 0.891↓ / 0.848↓ | 0.925 / 0.966 | 0.979 / 0.868↓ |
| [c7-grid](data/c7-grid.jsonl.gz) | 4 | C7 / C3 | 1.035 / 1.023 | 0.945 / 0.933 | 0.943 / 1.084 | 1.089 / 0.993 |
| [c7-confirm](data/c7-confirm.jsonl.gz) | 12 | C7 / center | 0.886↓ / 0.929 | 0.939 / 0.922↓ | 0.956 / 0.911↓ | 0.973 / 0.920↓ |
| [c7-confirm](data/c7-confirm.jsonl.gz) | 12 | C7 / C3 | 1.013 / 1.049 | 1.045 / 1.052 | 0.970 / 0.973 | 1.013 / 1.003 |
| [c8-grid](data/c8-grid.jsonl.gz) | 4 | S1 / #100 | 1.039 / 0.967 | 1.012 / 0.980 | 0.960 / 0.961 | 0.988 / 0.887 |
| [c8-grid](data/c8-grid.jsonl.gz) | 4 | C8 / #100 | 0.905↓ / 0.910 | 0.943 / 0.960 | 0.896 / 0.927↓ | 0.924 / 0.940 |
| [c8-grid](data/c8-grid.jsonl.gz) | 4 | C8 / R1 | 0.963 / 0.917 | 1.031 / 0.997 | 0.921 / 0.970 | 1.045↑ / 1.083 |
| [c8-grid](data/c8-grid.jsonl.gz) | 4 | C8 / S1 | 0.871↓ / 0.941 | 0.932 / 0.979 | 0.933 / 0.964 | 0.936 / 1.059 |
| [c8-confirm](data/c8-confirm.jsonl.gz) | 12 | C8 / center | 0.923↓ / 0.889↓ | 0.988 / 0.901↓ | 0.955↓ / 0.891↓ | 0.929↓ / 0.934↓ |
| [c8-confirm](data/c8-confirm.jsonl.gz) | 12 | C8 / R1 | 0.967 / 0.953 | 1.000 / 0.887↓ | 0.993 / 0.917↓ | 0.955 / 0.977 |
| [c8-confirm](data/c8-confirm.jsonl.gz) | 12 | C8 / S1 | 0.957↓ / 0.935↓ | 1.028 / 0.916 | 0.956 / 0.936↓ | 0.958 / 0.951 |
| [c9-grid](data/c9-grid.jsonl.gz) | 4 | F2 / #100 | 1.055 / 0.919↓ | 1.189 / 1.068 | 0.970 / 1.061 | 1.011 / 0.990 |
| [c9-grid](data/c9-grid.jsonl.gz) | 4 | R9 / #100 | 0.946↓ / 0.916 | 0.981 / 0.964 | 0.991 / 1.005 | 0.945 / 0.966 |
| [c9-grid](data/c9-grid.jsonl.gz) | 4 | R9 / R1 | 0.999 / 0.981 | 1.076 / 0.968 | 1.039 / 1.026 | 1.000 / 0.972 |
| [c9-grid](data/c9-grid.jsonl.gz) | 4 | C9 / #100 | 0.928↓ / 0.831↓ | 0.926 / 0.912↓ | 0.902↓ / 1.023 | 0.885↓ / 0.976 |
| [c9-grid](data/c9-grid.jsonl.gz) | 4 | C9 / C8 | 0.955 / 0.942 | 0.972 / 1.026 | 1.001 / 1.056 | 0.981 / 1.017 |
| [c10-grid](data/c10-grid.jsonl.gz) | 4 | S10 / #100 | 1.075 / 1.047 | 0.817 / 1.038 | 1.011 / 1.036 | 0.905 / 0.995 |
| [c10-grid](data/c10-grid.jsonl.gz) | 4 | S10 / S1 | 1.175↑ / 1.000 | 1.045 / 1.129↑ | 1.024 / 1.008 | 1.027 / 1.074 |
| [c10-grid](data/c10-grid.jsonl.gz) | 4 | C10 / #100 | 1.014 / 0.987 | 0.840 / 0.965 | 0.982 / 1.006 | 0.913 / 0.935↓ |
| [c10-grid](data/c10-grid.jsonl.gz) | 4 | C10 / C8 | 1.107↑ / 1.107↑ | 1.063 / 1.051 | 0.966 / 1.056 | 1.082 / 1.060 |
| [c11-grid](data/c11-grid.jsonl.gz) | 4 | S11 / #100 | 1.000 / 0.907↓ | 0.940 / 1.010 | 0.994 / 0.943 | 0.984 / 1.010 |
| [c11-grid](data/c11-grid.jsonl.gz) | 4 | S11 / S1 | 0.913 / 0.873 | 0.978 / 1.053 | 0.947 / 0.971 | 1.004 / 1.071 |
| [c11-grid](data/c11-grid.jsonl.gz) | 4 | C11 / #100 | 0.985 / 0.915 | 0.867 / 0.916 | 0.982 / 0.940↓ | 0.954 / 0.993 |
| [c11-grid](data/c11-grid.jsonl.gz) | 4 | C11 / C8 | 0.966 / 1.037 | 1.010 / 0.984 | 1.061 / 1.033 | 1.001 / 0.996 |
| [c8-targets](data/c8-targets.jsonl.gz) | 24 | R1 / center | 0.981 / 0.923↓ | 0.957↓ / 0.963 | 0.990 / 0.963 | 0.942↓ / 0.982 |
| [c8-targets](data/c8-targets.jsonl.gz) | 24 | S1 / center | 1.003 / 0.948↓ | 0.988 / 0.978 | 1.003 / 0.969 | 0.983 / 0.951↓ |
| [c8-targets](data/c8-targets.jsonl.gz) | 24 | C8 / center | 0.936↓ / 0.891↓ | 0.993 / 0.902↓ | 0.980 / 0.914↓ | 0.928↓ / 0.969 |
| [c8-targets](data/c8-targets.jsonl.gz) | 24 | C8 / R1 | 0.954 / 0.965 | 1.038 / 0.937 | 0.990 / 0.950↓ | 0.985 / 0.987 |
| [c8-targets](data/c8-targets.jsonl.gz) | 24 | C8 / S1 | 0.934↓ / 0.940↓ | 1.006 / 0.922↓ | 0.977 / 0.943↓ | 0.944↓ / 1.018 |
| [c12-grid](data/c12-grid.jsonl.gz) | 4 | S12 / #100 | 1.051 / 0.995 | 1.106 / 1.090 | 1.068 / 0.991 | 1.017 / 1.039 |
| [c12-grid](data/c12-grid.jsonl.gz) | 4 | S12 / S1 | 1.061 / 1.103 | 1.136 / 1.121 | 1.058 / 1.090↑ | 1.158↑ / 1.056 |
| [c12-grid](data/c12-grid.jsonl.gz) | 4 | C12 / #100 | 0.980 / 0.925 | 1.070 / 1.004 | 1.025 / 0.958↓ | 0.873 / 1.005 |
| [c12-grid](data/c12-grid.jsonl.gz) | 4 | C12 / C8 | 1.098↑ / 0.989 | 1.090 / 1.025 | 1.125↑ / 1.045 | 1.016 / 1.052 |
| [c13-grid](data/c13-grid.jsonl.gz) | 4 | S13 / #100 | 1.105 / 0.884 | 0.915 / 0.885 | 0.970 / 1.020 | 1.113 / 1.011 |
| [c13-grid](data/c13-grid.jsonl.gz) | 4 | S13 / S1 | 1.149 / 0.850 | 0.955 / 1.003 | 0.985 / 1.054 | 1.119 / 1.003 |
| [c13-grid](data/c13-grid.jsonl.gz) | 4 | C13 / #100 | 1.021 / 0.826 | 0.989 / 0.850 | 0.898↓ / 0.917↓ | 1.100 / 0.847↓ |
| [c13-grid](data/c13-grid.jsonl.gz) | 4 | C13 / C8 | 1.086 / 1.026 | 1.003 / 0.854 | 0.972 / 0.964 | 1.089 / 0.971↓ |
