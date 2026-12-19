# sunbird-plugins

Plugins I'm working on for [Sunbird](https://github.com/sunbird-tools/sunbird), the client mod for Discord Phoenix. These are preview builds of changes I've sent, or plan to send, to the official project.

This isn't an official Sunbird repository. If a plugin in the official catalog already does what you need, use that one.

## Plugins

| Plugin | Version | What's different from the official one | Sent as |
| --- | --- | --- | --- |
| [fix-embeds](plugins/fix-embeds) | 1.4.0 | Can also fix X, Instagram and TikTok links in messages you receive | [#805](https://github.com/sunbird-tools/sunbird/pull/805) |
| [pin-dms](plugins/pin-dms) | 0.1.1 | Finds DMs and groups that Discord loads late, and keeps each account's DMs apart | [#804](https://github.com/sunbird-tools/sunbird/pull/804) |
| [ignore-calls](plugins/ignore-calls) | 0.2.0 | Ignores people and groups from their right-click menu, for good or until you restart | Builds on [#802](https://github.com/sunbird-tools/sunbird/pull/802) |

The ready-to-install files are in [`dist`](dist), with their checksums in `SHA256SUMS`.

**About fix-embeds:** "Fix links you receive" is off by default. When it's on, your computer contacts a third-party site for each supported link you receive, and that site can see your IP address.

> [!WARNING]
> Leave "Fix links you receive" off in this 1.4.0 build. It follows redirects to any address, so a preview site could send your computer somewhere else, and that server would see your IP address too. The version being added to Sunbird in [#805](https://github.com/sunbird-tools/sunbird/pull/805) only follows redirects to the expected sites. Use that one once it's released.

## Install

You need the official Sunbird 0.8.5 or newer. I've only tested these on Windows 10.

1. Download the `.wasm` file you want from [`dist`](dist).
2. In Discord, open **Settings > Sunbird > Plugins > Install from File** and choose it.
3. Repeat for each plugin, then press Ctrl+R.

To go back, remove the plugin and install the official one from the catalog.

## Build

The sources build inside a Sunbird checkout: copy a folder from `plugins` over the one with the same name there, then build it as Sunbird builds its own plugins.

## Credits and license

These are modified versions of Sunbird's own plugins, and the original work belongs to the Sunbird contributors. fix-embeds is by cmdr-chara. pin-dms is based on Vencord's PinDMs by Ven and Aria. ignore-calls is by Prarambha369 and me, based on Equicord's IgnoreCalls by TheArmagan and thororen.

Licensed under the [EUPL 1.2](LICENSE), like Sunbird.
