#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| multron_lib::fuzzing::signatures(data));
