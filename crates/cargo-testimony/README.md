# cargo-testimony

The `cargo testimony build` and `cargo testimony check` commands for [Testimony](https://github.com/BleonaHalimi/testimony).

```shell
cargo install cargo-testimony
TESTIMONY_RECORD=1 cargo test    # record with laravel-testimony
cargo testimony build            # write docs/api/index.html
cargo testimony check            # fail CI when the docs are out of date
```

Run `cargo testimony --help` for the options. The [README](https://github.com/BleonaHalimi/testimony#readme) has the full steps.
