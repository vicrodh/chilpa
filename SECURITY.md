# Security policy

## Supported versions

Only the latest release of Chilpa gets security fixes. A fix ships in a new
release; older releases are not patched.

## Reporting a vulnerability

Do not open a public issue for a vulnerability.

Report it privately through GitHub: open the repository's **Security** tab
and choose **Report a vulnerability**. The report stays visible only to you
and the maintainer until a fix is published.

A useful report says:

- the Chilpa version and the platform (Linux, Windows or macOS, and how it
  was installed);
- what an attacker can do, and what they need first (a crafted file, a
  plugin, a server on the network, access to the account);
- the steps or a file that reproduces it.

Chilpa is maintained by one person. Expect an answer within two weeks. A
confirmed issue is fixed in the next release, and the advisory credits the
reporter unless they ask otherwise.

## Scope

In scope:

- the Chilpa application on every platform it ships for;
- reading untrusted media: audio files, tags, cover art, CUE sheets, disc
  images, playlists and lyrics;
- the plugin host: a plugin reaching files, the network or credentials
  beyond what its manifest grants;
- the checks on plugin packages and the plugin catalog;
- how Chilpa stores account credentials;
- the services Chilpa itself runs, `api.chilpa.app` and `lyrics.chilpa.app`.

Out of scope:

- plugins published by third parties: report those to their authors;
- the services a source plugin connects to;
- an attack that already needs control of the user's account or machine.
