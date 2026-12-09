# The QEMU smoke test

How phase 0 verified the built `nemo-speech` without the device in hand: an
AArch64 virtual machine closest to the R1's cortex-a53 that qemu can give,
booting a stock kernel with the binary and the model in its initramfs.

What was run (from a checkout with `out/asr/` built by
`scripts/build-asr.sh`):

1. **Kernel and busybox.** Fetch Alpine's aarch64 `linux-virt` and
   `busybox-static` packages (v3.22 was used) and unpack both with 7-Zip or
   `tar`; the kernel is `boot/vmlinuz-virt`, busybox is `bin/busybox.static`.
   The virtio network driver is a module in that kernel, so its `failover`,
   `net_failover` and `virtio_net` `.ko.gz` files (under
   `lib/modules/<version>/kernel/drivers/`) are gunzipped into the staging
   tree too.
2. **Stage the tree.** A directory holding, at its root: `init` (this
   directory's), `bin/busybox`, `usr/bin/nemo-speech`,
   `opt/asr/<model>.gguf`, `tmp/test.wav` and `tmp/silence.wav` (16 kHz mono
   PCM16 — a tone and a second of silence make honest fixtures; real speech
   belongs on the device), and `lib/modules/` with the four `.ko` files.
3. **Pack and boot.**

       python3 mkcpio.py STAGE initrd.cpio
       qemu-system-aarch64 -M virt -cpu cortex-a53 -smp 4 -m 4G \
           -kernel vmlinuz-virt -initrd initrd.cpio \
           -append "console=ttyAMA0 loglevel=7" \
           -netdev user,id=n0,hostfwd=tcp:127.0.0.1:18080-:8080 \
           -device virtio-net-device,netdev=n0 \
           -nographic -no-reboot

4. **Test from the host.** `./host-tests.sh test.wav silence.wav` waits for
   the guest's `/health` and `/ready`, then posts the WAVs to
   `/v1/audio/transcriptions` the way the firmware does. The guest logs
   everything to its serial console; stop qemu when the host tests are done.

The guest's own `init` runs `nemo-speech transcribe` on the tone first (its
exit code and elapsed time are on the console), then starts `serve` and polls
`/ready` from inside, then brings the network up for the host.