# Patches NeMo-Speech.cpp is built with

`scripts/build-asr.sh` fetches NeMo-Speech.cpp at its pinned commit and applies
the patches here, in name order, before building. Each is kept as a `git diff`
file so `git apply` and `git apply --reverse --check` both work on it.

## nemo-speech-static-asr-lib.patch

`src/asr/CMakeLists.txt` builds the ASR pipeline library as `SHARED` so desktop
consumers can link one `.so`. The R1 has no dynamic loader on its rootfs, so
the library must link into `nemo-speech` as an archive instead. The patch adds
a `NEMO_SPEECH_ASR_LIB_TYPE` variable, defaulting to `SHARED` exactly as
before, and uses it as the library type; the build passes
`-DNEMO_SPEECH_ASR_LIB_TYPE=STATIC`.

Upstream is free to rework this file; if the patch stops applying, the build
stops and says so rather than building something unverified.