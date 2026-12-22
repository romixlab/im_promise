//! The structs the derive macro refuses, each with the error it must give.

/// Every case in `tests/cases` fails to compile with the error in its `.stderr` file.
#[test]
fn refused_structs() {
    trybuild::TestCases::new().compile_fail("tests/cases/*.rs");
}
