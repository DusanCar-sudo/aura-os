# Aura adOS installer preview

The x86-64 ISO is an online installer. You can try the assistant in a virtual machine without attaching any disk. Choose **Explore apps with Aurora**. If prepared system partitions are present, use **Aurora** in the main menu.

1. Enter a number to toggle an optional app locally. You can choose from 14 apps including Firefox, Blender, Godot and LibreOffice.
2. For assistance, connect to the internet and type **ai** for text or **mic** to record eight seconds. Use a temporary OpenAI API key at the hidden prompt. OpenAI receives your request and current app selection. The microphone command sends the recording for transcription before asking whether to submit the transcript. API charges can apply. A working ALSA capture device is required for speech. Replies appear as text.
3. Try “I build games in Godot. Include a code editor and skip Blender.” Review additions and exclusions and type **y** to update the checklist. You can adjust it again. Type **save** to return or **back** to discard changes.
4. Saving a checklist never starts installation. Optional packages are downloaded alongside the required base packages during installation. The separate **Aura key** option saves a credential for the installed system. The assistant key is temporary.

## Disk requirements

Use a disposable virtual machine for evaluation. This preview requires UEFI, an existing FAT EFI system partition, a Btrfs partition labeled `aura`, and a FAT32 XBOOTLDR partition labeled `AURABOOT` on the same disk. A blank disk opens preview mode. Automatic partition creation is unavailable.

**Installing erases both aura (including home) and AURABOOT.** The installer updates boot files on the shared EFI partition. It does not format EFI. Back up all data elsewhere first. The desktop setup continues after reboot and requires internet access. Do not rely on this preview for a production reinstall.

## Build and test

On Arch Linux install archiso and git. Run `python3 tests/aurora-apps.py` and `tools/iso-build.sh /path/to/output`. Build on a filesystem with ample free space. The builder uses committed sources and writes SHA256SUMS next to the ISO. Verify the result with `sha256sum -c SHA256SUMS` in that directory.

For a safe preview, boot the image as a virtual CD without attaching a physical drive. The automated assistant test simulates a model response and checks invalid package rejection, manual selection and cancellation.
