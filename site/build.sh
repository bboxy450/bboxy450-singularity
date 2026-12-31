#!/bin/sh
# Assemble the public site into site/dist: the showcase files it loads plus the site layer. Production deployment runs in .github/workflows/site.yml.
set -eu
cd "$(dirname "$0")"
rm -rf dist && mkdir dist
for f in lab.css tokens.js logs.js lab.js components.js fixtures.js harness.js harness-demo.js showcase.js bboxy.png; do cp "../lab/web/$f" dist/; done
cp _headers llms.txt install.md site.css site.js sessions.js movement.js movement-data.js og.png dist/
cp -R movement live dist/
cp ../docs/den/public/den-view.js dist/
cp ../lab/live/Singularity.den dist/live/
# Change the download script URL when its content changes, even on a cached edge.
digest=$(shasum -a 256 dist/site.js | cut -c1-16)
sed "s|src=\"site.js\"|src=\"site.js?v=$digest\"|" index.html > dist/index.html
