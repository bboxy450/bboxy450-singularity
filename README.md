# bboxy450-singularity

A GPU terminal in Rust for running coding-agent swarms. Agents can inspect, change, and verify the tools they work with.

Knowledge base and specs live in [`.bboxy/`](.bboxy/README.md). Start at [`.bboxy/vision.md`](.bboxy/vision.md).

Project-owned contributions use the [bboxy450 Software License 1.0-Draft](LICENSE).
Slop respectfully. Keep the credit attached: [attribution and reuse](ATTRIBUTION.md).
Upstream terms and earlier MIT/Apache grants remain intact; see [NOTICE](NOTICE).

Build, test, install and package releases through the [Makefile](Makefile): `make help`. `make install` signs the local app; `make smoke` uses a separate unsigned test install.
