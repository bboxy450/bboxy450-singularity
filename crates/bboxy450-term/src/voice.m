// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
#import <AVFoundation/AVFoundation.h>

// Called on one recording worker. Ownership stays with that worker until finish.
void *bboxy_record(const char *path) {
    @autoreleasepool {
        if ([AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio] == AVAuthorizationStatusNotDetermined) {
            dispatch_semaphore_t ready = dispatch_semaphore_create(0);
            [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio completionHandler:^(BOOL ok) {
                dispatch_semaphore_signal(ready);
            }];
            if (dispatch_semaphore_wait(ready, dispatch_time(DISPATCH_TIME_NOW, 60LL*NSEC_PER_SEC))) return NULL;
        }
        if ([AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio] != AVAuthorizationStatusAuthorized) return NULL;
        NSURL *url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path]];
        NSDictionary *settings = @{ AVFormatIDKey:@(kAudioFormatLinearPCM), AVSampleRateKey:@16000,
          AVNumberOfChannelsKey:@1, AVLinearPCMBitDepthKey:@16, AVLinearPCMIsFloatKey:@NO };
        AVAudioRecorder *rec = [[AVAudioRecorder alloc] initWithURL:url settings:settings error:NULL];
        rec.meteringEnabled = YES;
        if (![rec recordForDuration:600]) return NULL;
        return (__bridge_retained void *)rec;
    }
}
float bboxy_level(void *handle) {
    @autoreleasepool {
        AVAudioRecorder *rec = (__bridge AVAudioRecorder *)handle;
        if (!rec.recording) return 1;
        [rec updateMeters];
        return [rec averagePowerForChannel:0];
    }
}
void bboxy_finish(void *handle) {
    @autoreleasepool {
        AVAudioRecorder *rec = (__bridge_transfer AVAudioRecorder *)handle;
        [rec stop];
    }
}
