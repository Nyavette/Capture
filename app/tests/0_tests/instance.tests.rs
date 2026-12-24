#[test]
fn takeover_is_consumed_once_and_expired_requests_are_ignored() {
    let now = unsafe { GetTickCount() };
    request_exit(now.wrapping_sub(TIMEOUT));
    assert!(!take_exit_request());
    request_exit(now.max(1));
    assert!(take_exit_request());
    assert!(!take_exit_request());
}
