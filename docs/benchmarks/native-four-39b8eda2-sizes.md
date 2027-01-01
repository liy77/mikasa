# Four compilers, Linux x86-64 (WSL2, 2027-01-01)

Timings, flags, versions and output checks: [native-four-39b8eda2.json](native-four-39b8eda2.json).
The measured `mikasa` was a release build of the tree committed as "Make compiled apps
and the CLI smaller and faster"; `39b8eda2` changes only the build cache.

Median compile / run, microseconds:

| case | Mikasa | Rust | C23 | Blood |
| --- | --- | --- | --- | --- |
| recurrence | 4919 / 37391 | 208527 / 40864 | 168270 / 40701 | 1743481 / 39228 |
| addsub | 4909 / 6635 | 208564 / 6816 | 169308 / 9314 | 1744005 / 8238 |
| branch | 4922 / 59251 | 207638 / 74054 | 171348 / 74734 | 1738356 / 77528 |
| calls | 4983 / 63438 | 209005 / 86131 | 171000 / 80258 | 1745970 / 94337 |
| signed | 4849 / 37405 | 212873 / 46265 | 170645 / 48913 | 1734720 / 47782 |
| links | 5402 / 20512 | 225056 / 22307 | 178764 / 21997 | 1737209 / 22202 |
| scale | 33692 / n/a | 248179 / n/a | 240443 / n/a | 1763465 / n/a |

Mikasa executables from `mikasa build --strict`:

| case | bytes | SHA-256 |
| --- | --- | --- |
| recurrence | 728 | `14f3f221cc9caa4379173fda919084c95e5aabd1963edc741aa3dbbc45eab80e` |
| addsub | 703 | `c1e63cd014e72251c9db8de3d45de96d76eded330b632ee1f8d72aedbe3c0546` |
| branch | 940 | `dfd95aa0a9558b0835e31dc0e37840d01993780e6e84db93e2566981d2abc792` |
| calls | 822 | `7d8c701e54e63af5108b42d5678e125d39108f0d50ea647481fd3343e2e83b8b` |
| signed | 838 | `b1ea720eaefbcc4cefdaa32f12ee45a69b4ea122a2fa6e1a53c7183aa85b2364` |
| links | 2055 | `cac9485a50ef801bad26910fdf1c4984ce5e2e3511c03b9da6184f51b8d64e1b` |

Rivals' executable sizes were not collected in this run.
