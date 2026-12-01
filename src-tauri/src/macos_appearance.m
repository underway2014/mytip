#import <Cocoa/Cocoa.h>
#import <WebKit/WebKit.h>
#include <stdbool.h>

static BOOL systemIsDark(void) {
    // Light normally has no AppleInterfaceStyle value in the global preferences domain.
    // An external writer may delete the key while this process still has a cached Dark value.
    CFPreferencesSynchronize(kCFPreferencesAnyApplication, kCFPreferencesCurrentUser, kCFPreferencesAnyHost);
    id style = CFBridgingRelease(CFPreferencesCopyValue(CFSTR("AppleInterfaceStyle"),
        kCFPreferencesAnyApplication, kCFPreferencesCurrentUser, kCFPreferencesAnyHost));
    return [style isEqual:@"Dark"];
}

@interface MyTipAppearance : NSObject
- (void)followView:(WKWebView *)view opaqueCard:(BOOL)opaqueCard;
@end

@implementation MyTipAppearance {
    NSMapTable<WKWebView *, NSNumber *> *_views;
    BOOL _dark;
}

- (instancetype)init {
    if ((self = [super init])) {
        _views = [NSMapTable weakToStrongObjectsMapTable];
        _dark = systemIsDark();
        // A preference update need not post the distributed appearance notification.
        // Share one coalescible timer across windows; only repaint when the value changes.
        NSTimer *timer = [NSTimer scheduledTimerWithTimeInterval:3 repeats:YES block:^(NSTimer *timer) {
            [self refresh];
        }];
        timer.tolerance = 0.5;
        [NSNotificationCenter.defaultCenter addObserver:self selector:@selector(systemChanged:)
            name:NSApplicationDidBecomeActiveNotification object:nil];
        [NSDistributedNotificationCenter.defaultCenter addObserver:self
            selector:@selector(systemChanged:) name:@"AppleInterfaceThemeChangedNotification"
            object:nil suspensionBehavior:NSNotificationSuspensionBehaviorDeliverImmediately];
    }
    return self;
}

- (void)followView:(WKWebView *)view opaqueCard:(BOOL)opaqueCard {
    [self refresh];
    [_views setObject:@(opaqueCard) forKey:view];
    [self applyToView:view];
}

- (void)refresh {
    BOOL current = systemIsDark();
    if (_dark == current) return;
    _dark = current;
    for (WKWebView *view in _views) [self applyToView:view];
}

- (void)applyToView:(WKWebView *)view {
    BOOL dark = _dark;
    if (@available(macOS 10.14, *)) {
        view.appearance = [NSAppearance appearanceNamed:dark ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua];
    }
    if ([_views objectForKey:view].boolValue) {
        NSColor *paper = dark ? [NSColor colorWithSRGBRed:36/255.0 green:35/255.0 blue:31/255.0 alpha:1]
                              : [NSColor colorWithSRGBRed:250/255.0 green:248/255.0 blue:243/255.0 alpha:1];
        view.window.backgroundColor = paper;
        if (@available(macOS 12.0, *)) view.underPageBackgroundColor = paper;
    }
    NSString *script = dark ? @"document.getElementById('dark-palette').media = 'all'"
                            : @"document.getElementById('dark-palette').media = 'not all'";
    [view evaluateJavaScript:script completionHandler:^(id result, NSError *error) {
        if (error) NSLog(@"MyTip: could not apply the appearance to the page: %@", error.localizedDescription);
    }];
}

- (void)systemChanged:(NSNotification *)notification {
    dispatch_async(dispatch_get_main_queue(), ^{ [self refresh]; });
}
@end

// Called on the main thread for each finished page, including reloads and new reminder windows.
void mytip_follow_appearance(void *rawView, bool opaqueCard) {
    static MyTipAppearance *observer;
    if (!observer) observer = [MyTipAppearance new];
    WKWebView *view = (__bridge WKWebView *)rawView;
    [observer followView:view opaqueCard:opaqueCard];
}
