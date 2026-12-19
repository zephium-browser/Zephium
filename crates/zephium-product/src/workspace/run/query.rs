/// Once the model has seen private inputs, the exported phrase must have
/// independent provenance in the person's own request.
pub(crate) fn public_query_allowed(query: &str, request: &str, private_context: bool) -> bool {
    if query.is_empty() || zephium_agentic::contains_recognized_secret(query) {
        return false;
    }
    if !private_context {
        return true;
    }
    let phrase = query.trim().to_lowercase();
    let request = request.to_lowercase();
    phrase != request.trim()
        && !phrase.is_empty()
        && request.match_indices(&phrase).any(|(start, _)| {
            !request[..start]
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric)
                && !request[start + phrase.len()..]
                    .chars()
                    .next()
                    .is_some_and(char::is_alphanumeric)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_export_uses_request_provenance_after_private_input() {
        let request = "Compare Mac mini M4 ports and storage";
        assert!(!public_query_allowed(request, request, true));
        assert!(public_query_allowed("Mac mini M4 ports", request, true));
        assert!(public_query_allowed(
            "Thunderbolt bandwidth",
            request,
            false
        ));
        assert!(!public_query_allowed(
            "confidential acquisition",
            request,
            true
        ));
        assert!(!public_query_allowed("ini M4", request, true));
        assert!(!public_query_allowed("storage Mac", request, true));
    }
}
