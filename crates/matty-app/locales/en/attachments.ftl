## File uploads and downloads (attachments.rs)

# A file's kind when its name has no extension.
attachments-file = File
# A picture in the drafts whose file name isn't known.
attachments-unnamed = Attachment
# The notice after a download. { $folder } is a path, such as ~/Downloads.
attachments-saved-to = Saved to { $folder }
attachments-saved = Saved
attachments-queued = Queued
attachments-too-big-one = { $name } is { $size }. Files must be under { $limit }.
attachments-too-big-many = { $count } files were not added. Files must be under { $limit }.
attachments-too-many-one = { $name } was not added: a message can carry { $max } files.
attachments-empty-one = { $name } is empty. It was added anyway.
attachments-empty-many = { $count } of the files are empty. They were added anyway.
attachments-too-many-many = { $count } files were not added: a message can carry { $max } files.
attachments-off = This server doesn't allow files in messages.
attachments-pasted-name = Image Pasted at { $when }
attachments-upload-failed = Not sent: an upload failed. Retry it or remove it, then send.
# $reason is a sentence, such as "The file is too big for this server."
attachments-upload-refused-one = Couldn't upload { $name }. { $reason }
attachments-upload-refused-many = Couldn't upload { $count } files. { $reason }
# The system's window for choosing or saving a file did not open.
attachments-no-dialog = Matty couldn't open the file dialog. On Linux it needs a desktop portal, such as xdg-desktop-portal-gtk.
attachments-downloading-percent = Downloading… { $percent }%
attachments-downloading-size = Downloading… { $size }
attachments-downloaded = Downloaded · { $meta }
# $reason is a sentence, such as "It's no longer there."
attachments-download-refused = Couldn't download { $name }. { $reason }
attachments-the-file = the file
attachments-download-failed = Download failed · Click to retry
# An image attachment that would not load; $meta is "PNG · 1.2 MB".
attachments-image-unavailable = Image didn't load · { $meta }
attachments-waiting = Waiting for uploads
attachments-sends-when-done = Sends when the uploads finish…
attachments-queued-offline = Queued: files upload when you're back online. You can send now.
# The drop overlay: a channel by its handle, or a conversation by its name.
attachments-drop-channel = Drop to upload to #{ $channel }
attachments-drop-conversation = Drop to upload to { $channel }

## The header's Downloads list (chrome.rs)

chrome-downloads = Downloads
chrome-downloads-clear = Clear all
chrome-downloads-saved = In { $folder }
chrome-downloads-failed = Download failed
# The folder button's accessible name on one download.
chrome-downloads-show = Show { $name } in its folder
chrome-downloads-show-tip = Show in folder
