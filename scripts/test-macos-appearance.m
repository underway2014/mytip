#import <Cocoa/Cocoa.h>
#import <WebKit/WebKit.h>
#include <stdbool.h>

void mytip_follow_appearance(void *view, bool opaqueCard);

static void waitUntil(BOOL (^ready)(void), NSString *failure) {
    NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:15];
    while (!ready()) {
        if (deadline.timeIntervalSinceNow <= 0) {
            NSLog(@"%@", failure);
            exit(1);
        }
        [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.02]];
    }
}

static void expectPalette(WKWebView *view, BOOL dark) {
    NSString *expected = dark ? @"all:#24231f" : @"not all:#faf8f3";
    __block NSString *actual;
    __block BOOL pending = NO;
    waitUntil(^BOOL{
        if ([actual isEqualToString:expected]) return YES;
        if (!pending) {
            pending = YES;
            [view evaluateJavaScript:@"document.getElementById('dark-palette').media + ':' + "
                @"getComputedStyle(document.documentElement).getPropertyValue('--paper').trim()"
                completionHandler:^(id value, NSError *error) {
                    if (![actual isEqual:value]) NSLog(@"Rendered %@, expected %@", value, expected);
                    if (error) NSLog(@"JavaScript evaluation failed: %@", error);
                    actual = value;
                    pending = NO;
                }];
        }
        return NO;
    }, [@"WKWebView did not switch to " stringByAppendingString:expected]);
}

static WKWebView *openPage(NSURL *file) {
    WKWebView *view = [[WKWebView alloc] initWithFrame:NSMakeRect(0, 0, 320, 200)];
    [view loadFileURL:file allowingReadAccessToURL:file.URLByDeletingLastPathComponent];
    waitUntil(^BOOL{ return view.URL != nil && !view.loading; }, @"Page did not load");
    mytip_follow_appearance((__bridge void *)view, false);
    return view;
}

static void changePreference(NSArray<NSString *> *args) {
    NSTask *task = [NSTask new];
    task.executableURL = [NSURL fileURLWithPath:@"/usr/bin/defaults"];
    task.arguments = args;
    NSError *error = nil;
    if (![task launchAndReturnError:&error]) {
        NSLog(@"%@", error);
        exit(1);
    }
    [task waitUntilExit];
    if (task.terminationStatus != 0) exit(1);
}

int main(int argc, char **argv) {
    @autoreleasepool {
        NSString *runner = NSProcessInfo.processInfo.environment[@"RUNNER_ENVIRONMENT"];
        if (argc != 2 || ![runner isEqual:@"github-hosted"]) return 2;
        [NSApplication sharedApplication];
        NSURL *file = [NSURL fileURLWithPath:[NSString stringWithUTF8String:argv[1]]];
        WKWebView *first = openPage(file);
        expectPalette(first, YES);
        NSLog(@"Cold dark launch passed");

        changePreference(@[@"delete", @"-g", @"AppleInterfaceStyle"]);
        expectPalette(first, NO);
        WKWebView *second = openPage(file);
        expectPalette(second, NO);
        NSLog(@"Live light switch and newly opened light window passed");

        changePreference(@[@"write", @"-g", @"AppleInterfaceStyle", @"-string", @"Dark"]);
        expectPalette(first, YES);
        expectPalette(second, YES);
        NSLog(@"Live dark switch passed in both windows");
    }
    return 0;
}
