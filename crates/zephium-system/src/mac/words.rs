//! The words in a picture, read by the system. It keeps much memory afterwards
//! and is very slow the first time, so only a helper calls it.

use objc2::rc::autoreleasepool;
use objc2::{sel, AnyThread as _};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSObjectProtocol as _};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};

use crate::lines::{in_order, Line};

/// `None` if the picture can't be read; empty if nothing is written in it.
pub fn words(picture: &[u8], sides: [u32; 2]) -> Option<String> {
    let [wide, high] = sides.map(f64::from);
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
        let lines = request
            .results()?
            .iter()
            .filter_map(|found| {
                let words = found.topCandidates(1).firstObject()?.string().to_string();
                // SAFETY: it only says where the line is, as parts of the
                // picture and counted from below.
                let at = unsafe { found.boundingBox() };
                let (left, bottom) = (at.origin.x * wide, (1. - at.origin.y) * high);
                Some(Line {
                    left: left as f32,
                    top: (bottom - at.size.height * high) as f32,
                    right: (left + at.size.width * wide) as f32,
                    bottom: bottom as f32,
                    words,
                })
            })
            .collect();
        Some(in_order(lines))
    })
}
