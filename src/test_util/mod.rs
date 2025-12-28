#[macro_export]
macro_rules! assert_match {
    ($pattern:expr, $input:expr, $match_string:expr) => {
        let gex_machine = compile($pattern).unwrap();
        let result = gex_machine.find($input);

        assert!(result.is_some());
        let result_match = result.unwrap();
        assert_eq!($match_string, &$input[result_match.start..result_match.end]);
    };
}

#[macro_export]
macro_rules! assert_full_match {
    ($pattern:expr, $input:expr) => {
        assert_match!($pattern, $input, $input)
    };
}

#[macro_export]
macro_rules! assert_no_match {
    ($pattern:expr, $input:expr) => {
        let gex_machine = compile($pattern).unwrap();
        let result = gex_machine.find($input);

        assert!(result.is_none());
    };
}

#[macro_export]
macro_rules! assert_capture_match {
    ($captures:expr, $idx:expr, $start:expr, $end:expr) => {
        assert_eq!(
            *$captures.get(&$idx).unwrap(),
            Match {
                start: $start,
                end: $end
            }
        );
    };
}

#[macro_export]
macro_rules! assert_captures {
        ($pattern:expr, $input:expr, $(($idx:expr, $start:expr, $end:expr)),+) => {
            let machine = compile($pattern).unwrap();

            let wrapped_captures = machine.captures($input);
            assert!(wrapped_captures.is_some());
            let captures = wrapped_captures.unwrap();
            $(
                assert_capture_match!(captures, $idx, $start, $end);
            )*

            assert_eq!(captures.len(), [$( $idx ),*].len());
        };
    }
