#import <AppKit/AppKit.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

// This callback consumes the Rust context exactly once. The paths are borrowed
// for the duration of the callback and originate exclusively from NSOpenPanel.
typedef void (*PTDSSelection)(void *, int, size_t, const char *const *);

void ptds_choose_sources(void *rawWindow, const char *directory, bool english, bool report,
                         void *context, PTDSSelection completion) {
    NSWindow *window = (__bridge NSWindow *)rawWindow;
    if (!window || ![NSThread isMainThread] || window.attachedSheet) {
        completion(context, -1, 0, NULL);
        return;
    }
    NSOpenPanel *panel = [NSOpenPanel openPanel];
    panel.message = english ? @"Choose a spreadsheet or report" : @"选择表格或检测报告";
    panel.canChooseFiles = YES;
    panel.canChooseDirectories = NO;
    panel.allowsMultipleSelection = !report;
    panel.allowedContentTypes = report ? @[UTTypePDF, UTTypePNG, UTTypeJPEG, UTTypeHEIC, UTTypeHEIF] : @[[UTType typeWithFilenameExtension:@"csv"], [UTType typeWithFilenameExtension:@"xlsx"], UTTypePNG];
    if (report) panel.message = english ? @"Choose a report to review" : @"选择要核对的报告";
    if (directory && *directory) {
        NSString *path = [NSString stringWithUTF8String:directory];
        if (path) panel.directoryURL = [NSURL fileURLWithPath:path isDirectory:YES];
    }
    [panel beginSheetModalForWindow:window completionHandler:^(NSModalResponse response) {
        if (response != NSModalResponseOK) {
            completion(context, 0, 0, NULL);
            return;
        }
        NSArray<NSURL *> *urls = panel.URLs;
        if (urls.count > 20) {
            completion(context, -2, 0, NULL);
            return;
        }
        const char *paths[20];
        for (NSUInteger i = 0; i < urls.count; ++i) {
            if (!urls[i].isFileURL || !(paths[i] = urls[i].fileSystemRepresentation)) {
                completion(context, -3, 0, NULL);
                return;
            }
        }
        completion(context, 1, urls.count, paths);
    }];
}
