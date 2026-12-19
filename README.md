# sunbird-plugins

Plugins I'm working on for [Sunbird](https://github.com/sunbird-tools/sunbird), the client mod for Discord Phoenix. These are preview builds of changes I've sent, or plan to send, to the official project.

This isn't an official Sunbird repository. If a plugin in the official catalog already does what you need, use that one.

## Plugins

| Plugin | Version | What's different from the official one | Sent as |
| --- | --- | --- | --- |
| [fix-embeds](plugins/fix-embeds) | 1.4.0 | Can also fix X, Instagram and TikTok links in messages you receive | [#805](https://github.com/sunbird-tools/sunbird/pull/805) |
| [pin-dms](plugins/pin-dms) | 0.1.1 | Finds DMs and groups that Discord loads late, and keeps each account's DMs apart | [#804](https://github.com/sunbird-tools/sunbird/pull/804) |

The ready-to-install files are in [`dist`](dist), with their checksums in `SHA256SUMS`.

**About fix-embeds:** "Fix links you receive" is off by default. When it's on, your computer contacts a third-party site for each supported link you receive, and that site can see your IP address.

## Credits and license

These are modified versions of Sunbird's own plugins, and the original work belongs to the Sunbird contributors. fix-embeds is by cmdr-chara. pin-dms is based on Vencord's PinDMs by Ven and Aria.

Licensed under the [EUPL 1.2](LICENSE), like Sunbird.
