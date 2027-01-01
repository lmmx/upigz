# Replications of C8 and the increment over R1

Each row is a separate comparison on the same shuffled mirrored calls. D / J for the release layouts, G for the ordinary Cargo consumer. Ratios below one favor the named candidate. A down or up arrow means the paired 95% interval falls wholly below or above one. Intervals are per cell without a multiple-test correction. The row links to the complete records. No ratios have been combined across runs.

When a duplicate exists, use the geometric center of two calls of the same release executable within each observation. Otherwise use the single release. The last column gives the duplicate relative to the first release. Treat a shift greater than 3% as a warning. The increment always uses the indicated parent directly.

* c8 uses `1f1d9166609471bdb29802d959895e801dbdd553`, src `c1cd2d3a859677f8ea982ce49a71d5ed61e2e63b`.
* r1 uses `75d97a66e29b4632374cdddff48757bc9ce7d06f`, src `0e66e0f070830fcd04136886efa68e5a36101cbf`.
* base uses `8e0b991e24758fcd5c908270e6d4a004c84fb09d`, src `297929210319aeb2d6a4fe4e47e8048b3249a6d7`.

## wd-256

| Contract | Workers | Run | Pairs | Wall / release | CPU / release | Wall / parent | CPU / parent | Duplicate wall |
|---|---:|---|---:|---:|---:|---:|---:|---:|
| stream | 16 | [c8-grid](data/c8-grid.jsonl.gz) | 4 | 0.905 / 0.887 | 0.905↓ / 0.910 | 0.942 / 0.892 | 0.963 / 0.917 | — |
| stream | 16 | [c8-confirm](data/c8-confirm.jsonl.gz) | 12 | 0.940↓ / 0.909↓ | 0.923↓ / 0.889↓ | 0.978 / 0.963 | 0.967 / 0.953 | 1.003 / 1.015 |
| stream | 16 | [c9-grid](data/c9-grid.jsonl.gz) | 4 | 0.987 / 0.913 | 0.972 / 0.882 | 1.044 / 0.939 | 1.026 / 0.945 | — |
| stream | 16 | [c10-grid](data/c10-grid.jsonl.gz) | 4 | 0.931 / 0.898↓ | 0.917↓ / 0.891↓ | 0.853↓ / 0.975 | 0.881 / 1.001 | — |
| stream | 16 | [c11-grid](data/c11-grid.jsonl.gz) | 4 | 1.051 / 0.920↓ | 1.019 / 0.882↓ | 1.020 / 0.948 | 0.993 / 0.918 | — |
| stream | 16 | [c8-targets](data/c8-targets.jsonl.gz) | 24 | 0.932↓ / 0.905↓ | 0.936↓ / 0.891↓ | 0.941 / 0.976 | 0.954 / 0.965 | 0.966 / 1.022 |
| stream | 16 | [c12-grid](data/c12-grid.jsonl.gz) | 4 | 0.918 / 0.950 | 0.893↓ / 0.936 | 0.990 / 1.062 | 0.963↓ / 1.051 | — |
| stream | 16 | [c13-grid](data/c13-grid.jsonl.gz) | 4 | 0.959↓ / 0.821 | 0.940 / 0.805 | 1.001 / 0.907↓ | 1.003 / 0.903↓ | — |
| stream | 16 | [c8-ordinary](data/c8-ordinary.jsonl.gz) | 8 | 0.904↓ | 0.917↓ | 0.980 | 0.986 | 1.063 |
| fresh | 20 | [c8-grid](data/c8-grid.jsonl.gz) | 4 | 0.941 / 0.997 | 0.943 / 0.960 | 1.027 / 1.039 | 1.031 / 0.997 | — |
| fresh | 20 | [c8-confirm](data/c8-confirm.jsonl.gz) | 12 | 0.986 / 0.910↓ | 0.988 / 0.901↓ | 0.991 / 0.902↓ | 1.000 / 0.887↓ | 1.008 / 0.963 |
| fresh | 20 | [c9-grid](data/c9-grid.jsonl.gz) | 4 | 0.990 / 0.898 | 0.953 / 0.889 | 1.037 / 0.904 | 1.045 / 0.892 | — |
| fresh | 20 | [c10-grid](data/c10-grid.jsonl.gz) | 4 | 0.829 / 0.942 | 0.790 / 0.918 | 0.948 / 0.931 | 0.908 / 0.930 | — |
| fresh | 20 | [c11-grid](data/c11-grid.jsonl.gz) | 4 | 0.885 / 0.944 | 0.858 / 0.931 | 1.025 / 0.930 | 1.000 / 0.953 | — |
| fresh | 20 | [c8-targets](data/c8-targets.jsonl.gz) | 24 | 1.011 / 0.907↓ | 0.993 / 0.902↓ | 1.039 / 0.944 | 1.038 / 0.937 | 1.000 / 1.028 |
| fresh | 20 | [c12-grid](data/c12-grid.jsonl.gz) | 4 | 0.978 / 0.950 | 0.982 / 0.980 | 1.007 / 1.023 | 1.012 / 1.027 | — |
| fresh | 20 | [c13-grid](data/c13-grid.jsonl.gz) | 4 | 0.989 / 1.020 | 0.987 / 0.995 | 1.072 / 1.100 | 1.101 / 1.087 | — |
| fresh | 20 | [c8-ordinary](data/c8-ordinary.jsonl.gz) | 8 | 0.992 | 0.984 | 1.026 | 1.024 | 1.071↑ |
| stream | 4 | [c8-grid](data/c8-grid.jsonl.gz) | 4 | 0.942 / 0.872↓ | 0.951 / 0.872↓ | 1.059 / 0.850 | 1.052 / 0.853 | — |
| stream | 4 | [c8-confirm](data/c8-confirm.jsonl.gz) | 12 | 0.903↓ / 0.898↓ | 0.908↓ / 0.898↓ | 0.959 / 1.013 | 0.954 / 0.995 | 1.044 / 0.957 |
| stream | 4 | [c9-grid](data/c9-grid.jsonl.gz) | 4 | 0.926 / 0.953 | 0.927 / 0.930 | 0.944 / 1.030 | 0.968 / 1.007 | — |
| stream | 4 | [c10-grid](data/c10-grid.jsonl.gz) | 4 | 0.938 / 1.009 | 0.908 / 0.977 | 0.947 / 0.933 | 0.931 / 0.928 | — |
| stream | 4 | [c11-grid](data/c11-grid.jsonl.gz) | 4 | 0.801 / 1.012 | 0.796 / 1.005 | 0.887 / 1.080 | 0.882 / 1.069 | — |
| stream | 4 | [c12-grid](data/c12-grid.jsonl.gz) | 4 | 0.928↓ / 0.891↓ | 0.939↓ / 0.877↓ | 0.825 / 0.890 | 0.852 / 0.896 | — |
| stream | 4 | [c13-grid](data/c13-grid.jsonl.gz) | 4 | 0.888 / 0.886 | 0.894 / 0.917 | 1.198 / 0.961 | 1.115 / 0.977 | — |
| stream | 4 | [c8-ordinary](data/c8-ordinary.jsonl.gz) | 8 | 1.017 | 0.999 | 1.049 | 1.029 | 0.986 |
| fresh | 4 | [c8-grid](data/c8-grid.jsonl.gz) | 4 | 0.978 / 0.908 | 0.951 / 0.920 | 0.884↓ / 0.916 | 0.886↓ / 0.915 | — |
| fresh | 4 | [c8-confirm](data/c8-confirm.jsonl.gz) | 12 | 0.973 / 0.927 | 0.969 / 0.914↓ | 1.033 / 0.965 | 1.026 / 0.942 | 0.971 / 0.967 |
| fresh | 4 | [c9-grid](data/c9-grid.jsonl.gz) | 4 | 0.939 / 1.025 | 0.936↓ / 1.036 | 0.933 / 1.084 | 0.923 / 1.101 | — |
| fresh | 4 | [c10-grid](data/c10-grid.jsonl.gz) | 4 | 1.013 / 0.918 | 1.008 / 0.900 | 1.057 / 1.001 | 1.045 / 1.000 | — |
| fresh | 4 | [c11-grid](data/c11-grid.jsonl.gz) | 4 | 0.964 / 0.841 | 0.971 / 0.842 | 0.994 / 0.947↓ | 1.013 / 0.933↓ | — |
| fresh | 4 | [c12-grid](data/c12-grid.jsonl.gz) | 4 | 0.988 / 0.936 | 0.989 / 0.942 | 0.966 / 0.972 | 0.973 / 0.992 | — |
| fresh | 4 | [c13-grid](data/c13-grid.jsonl.gz) | 4 | 1.009 / 0.917 | 0.985 / 0.922 | 0.965 / 0.829 | 0.951 / 0.822 | — |
| fresh | 4 | [c8-ordinary](data/c8-ordinary.jsonl.gz) | 8 | 0.919↓ | 0.930 | 1.008 | 1.022 | 1.027 |
| cli | 16 | [c8-grid](data/c8-grid.jsonl.gz) | 4 | 1.109 / 0.882 | 1.053 / 0.886 | 0.928 / 0.934 | 0.944 / 0.957↓ | — |
| cli | 16 | [c9-grid](data/c9-grid.jsonl.gz) | 4 | 0.992 / 0.950 | 0.958 / 0.933↓ | 0.896 / 0.926 | 0.921 / 0.919 | — |
| cli | 16 | [c10-grid](data/c10-grid.jsonl.gz) | 4 | 1.023 / 1.017 | 1.015 / 0.984 | 0.947 / 1.060 | 0.998 / 1.055↑ | — |
| cli | 16 | [c11-grid](data/c11-grid.jsonl.gz) | 4 | 0.960 / 0.835 | 0.952↓ / 0.820 | 0.965 / 0.985 | 0.996 / 0.973 | — |
| cli | 16 | [c12-grid](data/c12-grid.jsonl.gz) | 4 | 1.225 / 1.170 | 1.073 / 1.199 | 1.339 / 1.133 | 1.207 / 1.156 | — |
| cli | 16 | [c13-grid](data/c13-grid.jsonl.gz) | 4 | 0.940↓ / 0.891 | 0.964↓ / 0.848 | 0.883 / 0.920 | 0.900 / 0.865 | — |

## silesia

| Contract | Workers | Run | Pairs | Wall / release | CPU / release | Wall / parent | CPU / parent | Duplicate wall |
|---|---:|---|---:|---:|---:|---:|---:|---:|
| stream | 16 | [c8-grid](data/c8-grid.jsonl.gz) | 4 | 0.857 / 0.912↓ | 0.896 / 0.927↓ | 0.901↓ / 0.966 | 0.921 / 0.970 | — |
| stream | 16 | [c8-confirm](data/c8-confirm.jsonl.gz) | 12 | 0.964 / 0.908↓ | 0.955↓ / 0.891↓ | 1.006 / 0.933↓ | 0.993 / 0.917↓ | 1.006 / 0.990 |
| stream | 16 | [c9-grid](data/c9-grid.jsonl.gz) | 4 | 0.923 / 0.968 | 0.901 / 0.968 | 0.937 / 0.991 | 0.945 / 0.989 | — |
| stream | 16 | [c10-grid](data/c10-grid.jsonl.gz) | 4 | 1.043 / 0.957 | 1.016 / 0.953 | 0.994 / 0.990 | 1.007 / 0.999 | — |
| stream | 16 | [c11-grid](data/c11-grid.jsonl.gz) | 4 | 0.949 / 0.910 | 0.926 / 0.910 | 0.970 / 0.955 | 0.966 / 0.949 | — |
| stream | 16 | [c8-targets](data/c8-targets.jsonl.gz) | 24 | 0.987 / 0.919↓ | 0.980 / 0.914↓ | 0.986 / 0.955 | 0.990 / 0.950↓ | 1.025 / 0.996 |
| stream | 16 | [c12-grid](data/c12-grid.jsonl.gz) | 4 | 0.934 / 0.932↓ | 0.912↓ / 0.916↓ | 0.918 / 0.925 | 0.912 / 0.918 | — |
| stream | 16 | [c13-grid](data/c13-grid.jsonl.gz) | 4 | 0.941 / 0.939 | 0.924 / 0.951 | 0.950 / 0.802 | 0.936↓ / 0.824 | — |
| stream | 16 | [c8-ordinary](data/c8-ordinary.jsonl.gz) | 8 | 1.026 | 1.021 | 1.003 | 1.017 | 1.036 |
| fresh | 20 | [c8-grid](data/c8-grid.jsonl.gz) | 4 | 0.937 / 0.929 | 0.924 / 0.940 | 1.076↑ / 1.074 | 1.045↑ / 1.083 | — |
| fresh | 20 | [c8-confirm](data/c8-confirm.jsonl.gz) | 12 | 0.951↓ / 0.941 | 0.929↓ / 0.934↓ | 0.961 / 0.977 | 0.955 / 0.977 | 1.015 / 0.991 |
| fresh | 20 | [c9-grid](data/c9-grid.jsonl.gz) | 4 | 0.903↓ / 0.983 | 0.902 / 0.960 | 0.952 / 0.963 | 0.955 / 0.966 | — |
| fresh | 20 | [c10-grid](data/c10-grid.jsonl.gz) | 4 | 0.848 / 0.915↓ | 0.844↓ / 0.883↓ | 0.953↓ / 0.962 | 0.956 / 0.944 | — |
| fresh | 20 | [c11-grid](data/c11-grid.jsonl.gz) | 4 | 0.969 / 0.986 | 0.953 / 0.997 | 0.952 / 0.974 | 0.937 / 0.975 | — |
| fresh | 20 | [c8-targets](data/c8-targets.jsonl.gz) | 24 | 0.932↓ / 0.974 | 0.928↓ / 0.969 | 0.991 / 0.988 | 0.985 / 0.987 | 1.032 / 1.038 |
| fresh | 20 | [c12-grid](data/c12-grid.jsonl.gz) | 4 | 0.865 / 0.945 | 0.860↓ / 0.955 | 0.976 / 0.936 | 0.988 / 0.932 | — |
| fresh | 20 | [c13-grid](data/c13-grid.jsonl.gz) | 4 | 0.993 / 0.873↓ | 1.011 / 0.873↓ | 0.968↓ / 0.969 | 0.985 / 0.984 | — |
| fresh | 20 | [c8-ordinary](data/c8-ordinary.jsonl.gz) | 8 | 1.053 | 1.040 | 1.038 | 1.030 | 0.996 |
| stream | 4 | [c8-grid](data/c8-grid.jsonl.gz) | 4 | 0.941 / 0.899 | 0.923 / 0.903 | 0.969 / 0.975 | 0.957 / 0.972 | — |
| stream | 4 | [c8-confirm](data/c8-confirm.jsonl.gz) | 12 | 0.908↓ / 0.909↓ | 0.906↓ / 0.909↓ | 0.978 / 0.953 | 0.967 / 0.943 | 0.997 / 0.990 |
| stream | 4 | [c9-grid](data/c9-grid.jsonl.gz) | 4 | 0.932 / 0.890 | 0.935 / 0.901 | 0.916 / 1.009 | 0.942 / 0.969 | — |
| stream | 4 | [c10-grid](data/c10-grid.jsonl.gz) | 4 | 0.913↓ / 0.840 | 0.899↓ / 0.856 | 0.937↓ / 0.893 | 0.941↓ / 0.904 | — |
| stream | 4 | [c11-grid](data/c11-grid.jsonl.gz) | 4 | 0.896 / 0.863↓ | 0.910 / 0.848↓ | 0.937 / 0.904 | 0.949 / 0.898 | — |
| stream | 4 | [c12-grid](data/c12-grid.jsonl.gz) | 4 | 0.835 / 0.902 | 0.861 / 0.890 | 1.045 / 0.977 | 1.022 / 0.959 | — |
| stream | 4 | [c13-grid](data/c13-grid.jsonl.gz) | 4 | 0.778 / 0.883 | 0.828 / 0.875 | 0.966 / 0.949 | 0.974 / 0.918 | — |
| stream | 4 | [c8-ordinary](data/c8-ordinary.jsonl.gz) | 8 | 1.059 | 1.035 | 1.130 | 1.119 | 0.990 |
| fresh | 4 | [c8-grid](data/c8-grid.jsonl.gz) | 4 | 0.919↓ / 0.941 | 0.927↓ / 0.942 | 0.948 / 0.869 | 0.952 / 0.910 | — |
| fresh | 4 | [c8-confirm](data/c8-confirm.jsonl.gz) | 12 | 0.947 / 0.954 | 0.946 / 0.930↓ | 0.976 / 1.008 | 0.967 / 0.983 | 1.006 / 0.927↓ |
| fresh | 4 | [c9-grid](data/c9-grid.jsonl.gz) | 4 | 0.955 / 0.938 | 0.948 / 0.935 | 0.995 / 0.916 | 0.989 / 0.909 | — |
| fresh | 4 | [c10-grid](data/c10-grid.jsonl.gz) | 4 | 0.958↓ / 1.030 | 0.946↓ / 1.029 | 0.997 / 0.955 | 0.990 / 0.965 | — |
| fresh | 4 | [c11-grid](data/c11-grid.jsonl.gz) | 4 | 0.892 / 0.873 | 0.884 / 0.884 | 0.920 / 1.010 | 0.908 / 1.010 | — |
| fresh | 4 | [c12-grid](data/c12-grid.jsonl.gz) | 4 | 0.909 / 0.807 | 0.928 / 0.811 | 0.855↓ / 0.937 | 0.858↓ / 0.939 | — |
| fresh | 4 | [c13-grid](data/c13-grid.jsonl.gz) | 4 | 0.896 / 0.972 | 0.924 / 0.970 | 1.027 / 0.985 | 1.026 / 0.990 | — |
| fresh | 4 | [c8-ordinary](data/c8-ordinary.jsonl.gz) | 8 | 1.018 | 1.020 | 1.063 | 1.052 | 0.982 |
| cli | 16 | [c8-grid](data/c8-grid.jsonl.gz) | 4 | 0.995 / 0.905 | 1.020 / 0.896 | 1.015 / 0.976 | 1.019 / 0.964 | — |
| cli | 16 | [c9-grid](data/c9-grid.jsonl.gz) | 4 | 0.955 / 1.049 | 0.947 / 1.052 | 0.954 / 1.033 | 0.958 / 1.054 | — |
| cli | 16 | [c10-grid](data/c10-grid.jsonl.gz) | 4 | 0.884 / 0.861 | 0.918 / 0.876↓ | 0.967 / 0.972 | 0.947 / 0.950 | — |
| cli | 16 | [c11-grid](data/c11-grid.jsonl.gz) | 4 | 1.104 / 0.938↓ | 1.052 / 0.938↓ | 1.072 / 1.027 | 1.027 / 1.016 | — |
| cli | 16 | [c12-grid](data/c12-grid.jsonl.gz) | 4 | 1.038 / 0.902 | 0.980 / 0.943 | 0.918 / 0.963 | 0.951 / 0.943 | — |
| cli | 16 | [c13-grid](data/c13-grid.jsonl.gz) | 4 | 0.861 / 0.950 | 0.863 / 0.951 | 0.889 / 1.067 | 0.914 / 1.051 | — |
