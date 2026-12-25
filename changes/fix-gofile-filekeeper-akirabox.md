### Fixed

- **Gofile, Filekeeper and FileMirage links download the file**
  ([#2730](https://github.com/anefzaoui/misterdownloadmanager/issues/2730)): a link to one of these
  file hosts' pages was refused, or its web page was saved under the file's name and called
  complete. MDM now gets the file itself, and a Gofile folder's files are listed in Link grabber.
  An AkiraBox, Buzzheavier or Viking File page, which only a person in a browser can get past, says
  to open it there instead of being saved as the file. A Gofile link or a Google Drive folder sent
  with the browser's right-click command is read for its files, as a pasted one is.
