## Offline mode (iPhone): only downloaded songs, by hand or while there's no signal

offline-mode = Offline mode
offline-mode-desc = Shows and plays only your downloaded songs. Turns on by itself when there's no signal.
offline-mode-by-hand = On until you turn it off. Only your downloaded songs are shown and played.
offline-mode-by-itself = No signal, so only your downloaded songs are shown. This turns off when the signal is back.
offline-mode-lost = No signal. Showing your downloaded songs.
offline-mode-back = You're back online
offline-mode-only = Offline mode is on. Only your downloaded songs are shown.
# Over the list of downloaded songs, as nav-offline-downloads on a computer.
offline-mode-downloads = Songs saved on this device. They play from their files, so they work offline and without signing in.

## Settings › Storage (iPhone)

storage-total = Space used
storage-total-desc = Your downloads, and what's kept so things load faster.
# { $size } is a size, such as 1.4 GB.
storage-downloads-size = { $count ->
    [one] { $size } · 1 song
   *[other] { $size } · { $count } songs
}
storage-no-downloads = No downloaded songs
storage-delete-all = Delete all
storage-covers = Covers
storage-covers-desc = Album art and pictures. They load again as you see them.
storage-played = Played songs
storage-played-desc = Songs kept after playing, so playing them again uses no data.
storage-rest = Lyrics and other files
storage-rest-desc = Lyrics and translations looked up before. Lyrics of downloaded songs stay.
storage-freed = Freed { $size }
storage-delete-downloads = Delete all downloads
storage-delete-title = Delete all downloads?
storage-delete = Delete
storage-delete-body = { $count ->
    [one] 1 song ({ $size }) is deleted from this device. Your playlists, likes and account stay as they are.
   *[other] { $count } songs ({ $size }) are deleted from this device. Your playlists, likes and account stay as they are.
}
storage-delete-body-unmeasured = Every downloaded song is deleted from this device. Your playlists, likes and account stay as they are.
storage-delete-kept = Playlists set to Keep downloaded, and Download liked songs, are switched off so the songs don't come back by themselves.
storage-downloads-deleted = Downloads deleted: { $size } freed
storage-delete-failed = { $count ->
    [one] 1 song couldn't be deleted
   *[other] { $count } songs couldn't be deleted
}
