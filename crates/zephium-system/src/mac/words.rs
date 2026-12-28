//! The words in a picture, read by the system. It keeps much memory afterwards
//! and is very slow the first time, so only a helper calls it.

use objc2::rc::autoreleasepool;
use objc2::{sel, AnyThread as _};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSObjectProtocol as _};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};

/// `None` if the picture can't be read; empty if nothing is written in it.
pub fn words(picture: &[u8]) -> Option<String> {
    autoreleasepool(|_| {
        let request = VNRecognizeTextRequest::new();
        request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
        request.setUsesLanguageCorrection(true);
        if request.respondsToSelector(sel!(setAutomaticallyDetectsLanguage:)) {
            request.setAutomaticallyDetectsLanguage(true);
        }
        let data = NSData::with_bytes(picture);
        let reader = VNImageRequestHandler::initWithData_options(
            VNImageRequestHandler::alloc(),
            &data,
            &NSDictionary::new(),
        );
        let asked: &VNRequest = &request;
        reader
            .performRequests_error(&NSArray::from_slice(&[asked]))
            .ok()?;
        let mut lines: Vec<(f64, f64, String)> = request
            .results()?
            .iter()
            .filter_map(|found| {
                let line = found.topCandidates(1).firstObject()?.string().to_string();
                // SAFETY: it only says where the line is, counted from below.
                let at = unsafe { found.boundingBox() };
                Some((at.origin.y + at.size.height, at.origin.x, line))
            })
            .collect();
        lines.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.total_cmp(&b.1)));
        let lines: Vec<_> = lines.into_iter().map(|(_, _, line)| line).collect();
        Some(lines.join("\n"))
    })
}
