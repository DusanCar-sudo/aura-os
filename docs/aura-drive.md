# Aura Drive

Open Aura Drive in the app menu to view queued uploads, active transfers and errors. Open a folder from there, Aura Files or Dolphin. Both user services start at login and require bigdata for the private write cache. The dashboard talks to rclone through user-only Unix sockets.

- Google Drive is writable at `/mnt/aura-drive/gdrive`.
- LeanProIQ is read-only at `/mnt/aura-drive/gdrive-leanproiq` until the account quota is confirmed.
- Move within the same Drive using cut and paste. For transfers between local storage and Drive, copy first. Aura Files blocks the copy-and-delete fallback on failed Drive moves. Other file managers may still delete originals after writing only to the local cache.
- Wait for pending uploads to clear, check for errors and verify important copies independently before deleting originals. An empty queue alone does not prove integrity or connectivity. The mount is live, so changes and deletions can propagate to Google Drive.
- For large collections use smaller batches. The 12 GiB cache target and 20 GiB free-space target cannot evict open or pending files. Never clear the cache while uploads are pending. A restarted mount can retry cached uploads. A partially uploaded file may start over.
- To diagnose the main mount, run `systemctl --user status aura-drive@gdrive.service`. To stop it after verifying completion, close open files and run `systemctl --user stop aura-drive@gdrive.service`. Start again with `systemctl --user start aura-drive@gdrive.service`.

## Transfer limits

Google documents a 750 GB upload and copy limit per day for Workspace users, 5 TB per upload and 750 GB per copy. API quota and backend throttling can return 403 or 429. Check the reason before retrying. Archive small files only if individual browsing is unnecessary. A ZIP reduces requests but still counts toward storage and transfer limits. Both configured remotes use the shared rclone client. Avoid duplicate names within a folder.

[Google Drive quotas](https://developers.google.com/workspace/drive/api/guides/quotas) · [rclone Drive](https://rclone.org/drive/) · [rclone mount caching](https://rclone.org/commands/rclone_mount/)
