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

static NSWindow *openPage(NSURL *url, BOOL opaqueCard) {
    NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 320, 200)
        styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
    WKWebView *view = [[WKWebView alloc] initWithFrame:NSMakeRect(0, 0, 320, 200)];
    window.contentView = view;
    window.opaque = opaqueCard;
    window.backgroundColor = NSColor.clearColor;
    [window orderFront:nil];
    [view loadRequest:[NSURLRequest requestWithURL:url]];
    waitUntil(^BOOL{ return view.URL != nil && !view.loading; }, @"Page did not load");
    mytip_follow_appearance((__bridge void *)view, opaqueCard);
    return window;
}

static void expectWindow(NSWindow *window, BOOL dark, BOOL opaqueCard) {
    WKWebView *view = (WKWebView *)window.contentView;
    expectPalette(view, dark);
    NSColor *paper = dark ? [NSColor colorWithSRGBRed:36/255.0 green:35/255.0 blue:31/255.0 alpha:1]
                          : [NSColor colorWithSRGBRed:250/255.0 green:248/255.0 blue:243/255.0 alpha:1];
    if (opaqueCard ? ![window.backgroundColor isEqual:paper] : window.backgroundColor.alphaComponent != 0) {
        NSLog(@"Unexpected native window background: %@", window.backgroundColor);
        exit(1);
    }
}

int main(int argc, char **argv) {
    @autoreleasepool {
        if (argc != 2) return 2;
        [NSApplication sharedApplication];
        NSURL *url = [NSURL URLWithString:[NSString stringWithUTF8String:argv[1]]];
        NSApp.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
        NSWindow *first = openPage(url, NO);
        expectWindow(first, YES, NO);
        NSLog(@"Cold dark launch passed");

        NSApp.appearance = [NSAppearance appearanceNamed:NSAppearanceNameAqua];
        expectWindow(first, NO, NO);
        NSWindow *second = openPage(url, YES);
        expectWindow(second, NO, YES);
        NSLog(@"Live light switch and newly opened light window passed");

        [first orderOut:nil];
        NSApp.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
        expectWindow(second, YES, YES);
        [first orderFront:nil];
        expectWindow(first, YES, NO);
        NSLog(@"Live dark switch passed in both windows");
    }
    return 0;
}
