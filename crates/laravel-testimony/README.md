# laravel-testimony

Records a Laravel Rust app's real API requests and responses while its tests run, for [Testimony](https://github.com/BleonaHalimi/testimony) to turn into docs.

```rust
Application::configure()
    .with_providers(|providers| {
        providers.add(laravel_testimony::TestimonyServiceProvider);
    })
```

Then run `TESTIMONY_RECORD=1 cargo test` and `cargo testimony build`. Recording is off unless `TESTIMONY_RECORD` is set, and passwords, tokens, cookies and login headers are hidden before anything is saved. The [README](https://github.com/BleonaHalimi/testimony#readme) has the full steps.
