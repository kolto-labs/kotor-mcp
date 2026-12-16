# Play the Sky Study template with reone

Sky Study uses Odyssey data formats for both KotOR editions. Generate each game root in a new directory. The original scenario starts on a textured platform with a controllable character, a walkmesh, and a scripted threshold.

```sh
cargo install --git https://github.com/kolto-labs/kotor-mcp \
  --rev 46fdc40ece75c4e0182ef1847d64419853d55312 --locked kq-cli
kq init-game --game k1 --output "$PWD/sky-study-k1"
kq init-game --game k2 --output "$PWD/sky-study-k2"
```

## Build the runtime

The Linux playtest used a local reone build at commit `17f4f0ca0b92a35957575024e6baa80c8e45ffe5`. The commands below use its public parent, `020b32fd9eee169c51fb9540a66ad2c1c96e44b7`. The supplied [edition detection patch](reone-original-root.patch) applies to that parent and lets reone recognize a generated root from its KEY and one edition-specific INI. The recorded playtest covers the local build. Apply the patch in a disposable reone checkout. The patch is offered under reone's GPL-3.0-or-later terms.

Set `KQ_SOURCE` to the absolute path of your kotor-mcp checkout. The build requires CMake, Ninja, a C++17 compiler, Boost (program_options, exception and json), SDL3, OpenGL, OpenAL and libmad development files.

```sh
git clone https://github.com/OpenKotOR/reone.git sky-study-reone
git -C sky-study-reone checkout --detach 020b32fd9eee169c51fb9540a66ad2c1c96e44b7
git -C sky-study-reone apply "$KQ_SOURCE/docs/reone-original-root.patch"
cmake -S sky-study-reone -B sky-study-reone/build -G Ninja \
  -DCMAKE_BUILD_TYPE=Release -DENABLE_MOVIE=OFF -DBUILD_TESTS=OFF \
  -DBUILD_LAUNCHER=OFF -DBUILD_TOOLKIT=OFF -DBUILD_DATAMINER=OFF \
  -DBUILD_GFF2JSON=OFF -DBUILD_UNERF=OFF
cmake --build sky-study-reone/build
```

## Enter the room

The direct-entry command runs the original `study` module. Keep the runtime working directory beside the generated `shaderpack.erf`. Set `study_root` to the absolute path of either generated game directory.

```sh
commands=$(mktemp)
printf 'warp study\n' > "$commands"
(
  cd sky-study-reone/build/bin
  ./engine --game "$study_root" --commands-file "$commands" \
    --width 800 --height 600 --pbr false --ssao false --ssr false --fxaa false \
    --logsev 0 --logch -1
)
rm -f "$commands"
```

Hold **W** toward the threshold, then cross it again with **S**. The runtime log shows a first crossing and a repeat crossing. These messages are emitted by the compiled original script included in the module. This launch route covers movement, collision and an in-session global state change. It enters the room directly and does not exercise the retail menus or save/reload.

[Public reone source](https://github.com/OpenKotOR/reone/tree/020b32fd9eee169c51fb9540a66ad2c1c96e44b7)
