# Cloud Malware Scan License Agreement

This is the license agreement that Multron Download Manager shows before its first Multron Cloud scan (agreement version 2). The app shows a short version in the language you use and links to this text, which is the full and binding version. Version 1 was the agreement shared with Multron Win Cleaner.

> [!WARNING]
> **Test version**
>
> Multron Cloud is a test version, published so it can be tried thoroughly and made stable. It may report false positives: clean files marked as malicious or suspicious. To correct them, scanned files and their results are sent to the cloud and may be reviewed by viruskov.com analysts. Results and behavior may still change, so check a detection before you delete a file.

> [!NOTE]
> **In short:** Multron Download Manager checks finished downloads with viruskov.com. It first sends the SHA-256 hash, name, size and folder of each file, with your user folder replaced by `%USERPROFILE%`; it uploads a file only when the cloud does not know it yet. When a download is found malicious or suspicious, the address it was downloaded from and the page it came from are sent too, without the part after `?`. By default only programs and scripts are scanned automatically. You can turn off automatic scanning and the sending of addresses in Settings › Multron Cloud.

## 1. What Multron Cloud does

Multron Cloud checks your downloads for malicious software, separately from your antivirus. Multron Download Manager (the "Software") sends information about the files, and when needed the files themselves, to the cloud scanning servers of viruskov.com, where they are examined by the viruskov.com OPEN-EDR engine. The result for each file is sent back to the Software and shown on the download as "Multron Cloud".

## 2. Which files are checked

- **Automatic scan:** while *Scan finished downloads with Multron Cloud* is on, every finished download of the selected file types is checked. By default these are programs and scripts, for example .exe, .msi, .dll, .bat, .cmd, .ps1, .vbs and .js files. You can change the types, choose all files or turn automatic scanning off.
- **Scan for malware and Scan all:** the buttons check the downloads you choose, of every file type.
- **Before opening:** while *Check again before opening* is on, a download that was never scanned or whose last scan is too old is checked before it opens.
- **Archives:** the files inside an archive are checked when you ask for it. A password-protected archive is unpacked on your computer into a private folder; the password is not saved and not sent, and the folder is deleted afterwards.

Files larger than the upload limit you set are checked by their hash only and never uploaded.

## 3. What is sent

For each file the Software first sends its SHA-256 hash, file name, size and the folder it is in. In the folder, your user folder is replaced with `%USERPROFILE%`, so your user name is not sent with the folder. The content of the file is uploaded only when the cloud does not know the file yet, or when the cloud could not classify it and it was not analyzed from your computer in the last 24 hours. Uploads may be compressed with Brotli.

## 4. Download addresses of threats

While *Send the download address of threats* is on, which it is by default, the Software sends the following when a download is found malicious or suspicious: the file's SHA-256 hash, its name, the verdict, the address the file was downloaded from and the address of the page it came from, if the browser reported one. This helps viruskov.com find new malware sites and block them sooner.

- The part of an address after `?` and after `#`, and any user name or password inside an address, are removed before it is sent, because they may contain sign-in tokens or personal information.
- Addresses on your own computer or your local network (for example `localhost`, `192.168.x.x` or names without a dot) and addresses that are not `http` or `https` are never sent.
- Nothing is sent for files that are clean, possibly clean or unknown.

viruskov.com may scan the addresses it receives, store them with the file's hash, use them to write detection rules and block lists, and publish addresses that serve malware, as described in section 6. You can turn this off at any time in Settings › Multron Cloud; addresses already sent stay with viruskov.com.

## 5. Transfer, processing and storage

Information and files are transferred over an encrypted TLS connection. Uploaded files, their hashes, file names, folders, the addresses of threats, the IP address they were sent from and the scan results may be stored on the viruskov.com servers. They may be used to detect and analyze malware, to write detection signatures and block lists and to train and test machine learning models, including neural networks. Trained models, signatures and block lists may be shipped with software or published; they do not contain your files. IP addresses are seen only by viruskov.com analysts and operators; they are never published on the website or in the API and are not shared with other users. Files, folders, addresses and IP addresses are not sold to third parties.

## 6. What is published on viruskov.com

For each scanned file viruskov.com may publish on its file page and in its API: the SHA-256 hash, the verdict and threat name, the file names it was seen with, its size, when it was first and last seen, how often it was seen, the static analysis report and the result of a human analysis with its public note. For binary files such as programs and libraries, the report includes the text strings found in the file. For text files the strings are not published, because they are the content of the file itself; only researchers with a viruskov.com API key can see them. For malicious and suspicious files, the addresses they were downloaded from may be published as malware sites. The hashes of newly seen malicious and suspicious files are published in a daily list, and overall statistics are published without anything that identifies you.

## 7. Your IP address

The servers see the IP address you connect from. It is used to limit the number of connections and requests, to block abuse and to keep the service running, and it is recorded in the server's connection log and stored with the files you send. This shows from how many different sources a file was seen, which helps to tell common clean software from malware, and it is used to find automated uploads and other abuse. Addresses that abuse the service may be blocked.

## 8. Analyst review, signatures and sharing with researchers

viruskov.com analysts may open and examine the files you send, give them a verdict and write detection signatures from them. New signatures are run over the stored files to find related samples, and the verdicts of the matching files may change. Files found to be malicious or suspicious, and the addresses they came from, may be shared with security researchers and antivirus vendors who have a viruskov.com API key, for research and detection. Clean files are not shared.

## 9. Your responsibilities

You confirm that you have the right to send the selected files for analysis. Do not scan files that contain confidential data of other persons unless you are allowed to share them.

## 10. Scan results

Scan results are provided for information only. A detection does not prove that a file is harmful, and a clean result does not guarantee that a file is safe. You decide whether to delete, quarantine or open a file. Deleted files may not be recoverable.

## 11. No warranty

Multron Cloud is provided "as is" and "as available", without warranties of any kind, express or implied, including warranties of merchantability, fitness for a particular purpose and non-infringement. The service may be interrupted, changed or discontinued at any time.

## 12. Limitation of liability

To the maximum extent permitted by applicable law, the developers of the Software and the operators of viruskov.com are not liable for any indirect, incidental, special or consequential damages, loss of data or damage to your system that result from using, or being unable to use, Multron Cloud.

## 13. Withdrawing consent

You can stop using Multron Cloud at any time: turn off automatic scanning and the sending of addresses, hide the scan buttons, or remove the agreement checkbox in Settings › Multron Cloud. This agreement continues to apply to information that was sent before you stopped.

## 14. Changes and your legal rights

This agreement may be updated. When it changes, you are asked to accept the new version before your next Multron Cloud scan. Nothing in this agreement limits rights you have under mandatory consumer or data protection law, such as the GDPR or the Turkish Personal Data Protection Law (KVKK).

---

Version 2
