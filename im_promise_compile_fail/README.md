# im_promise_compile_fail

The structs `#[derive(Statuses)]` refuses, each with the error it must give. After a wanted change of an error, write
the `.stderr` files anew:

```sh
TRYBUILD=overwrite cargo test -p im_promise_compile_fail
```
