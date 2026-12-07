# Test plugin

`tests/probe` is the plugin the host tests in `crates/openrage-plugins` run to
check the sandbox, the limits, the permissions and the views. It is not shipped.

The plugin SDK, the example plugins and the GTA VI decompiler are in
**[openRAGE-org/openrage-plugins](https://github.com/openRAGE-org/openrage-plugins)**;
the release archives come with the examples built from there. How to write a
plugin: **[Writing plugins](https://openrage.dev/plugins/)**.

The probe and `crates/openrage-plugins/wit/plugin.wit` are licensed under MIT OR
Apache-2.0 ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)),
unlike the rest of OpenRAGE (GPL-3.0-only).
