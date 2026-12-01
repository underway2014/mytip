// CI-only observer for the computed colors in the running calendar. This code is not in the DMG.
static void inspectCalendarView(NSView *node, NSString *report) {
    if ([node isKindOfClass:WKWebView.class]) {
        NSString *script = @"(() => { const day = document.querySelector('.sheet .bigdate'); if (!day) return ''; "
          @"return getComputedStyle(document.documentElement).getPropertyValue('--paper').trim() + '|' + getComputedStyle(day).color; })()";
        [(WKWebView *)node evaluateJavaScript:script completionHandler:^(id value, NSError *err) {
            if ([value isKindOfClass:NSString.class] && [value length]) {
                [value writeToFile:report atomically:YES encoding:NSUTF8StringEncoding error:nil];
            }
        }];
        return;
    }
    for (NSView *subview in node.subviews) inspectCalendarView(subview, report);
}

@interface MyTipRenderedColorProbe : NSObject
@end
@implementation MyTipRenderedColorProbe
+ (void)load {
    [NSNotificationCenter.defaultCenter addObserverForName:NSApplicationDidFinishLaunchingNotification
        object:nil queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *note) {
            NSString *report = NSProcessInfo.processInfo.environment[@"MYTIP_RENDER_REPORT"];
            if (!report) return;
            [NSTimer scheduledTimerWithTimeInterval:0.35 repeats:YES block:^(NSTimer *timer) {
                for (NSWindow *window in NSApp.windows) inspectCalendarView(window.contentView, report);
            }];
        }];
}
@end
