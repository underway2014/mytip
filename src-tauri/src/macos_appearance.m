#import <Cocoa/Cocoa.h>
#import <WebKit/WebKit.h>
#include <stdbool.h>

static BOOL appIsDark(void) {
    if (@available(macOS 10.14, *)) {
        NSAppearanceName match = [NSApp.effectiveAppearance bestMatchFromAppearancesWithNames:
            @[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]];
        return [match isEqualToString:NSAppearanceNameDarkAqua];
    }
    return NO;
}

static char appearanceContext;

@interface MyTipAppearance : NSObject
- (void)followView:(WKWebView *)view opaqueCard:(BOOL)opaqueCard;
@end

@implementation MyTipAppearance {
    NSMapTable<WKWebView *, NSNumber *> *_views;
}

- (instancetype)init {
    if ((self = [super init])) {
        _views = [NSMapTable weakToStrongObjectsMapTable];
        if (@available(macOS 10.14, *)) {
            [NSApp addObserver:self forKeyPath:@"effectiveAppearance" options:0 context:&appearanceContext];
        }
    }
    return self;
}

- (void)followView:(WKWebView *)view opaqueCard:(BOOL)opaqueCard {
    [_views setObject:@(opaqueCard) forKey:view];
    [self applyToView:view dark:appIsDark()];
}

- (void)observeValueForKeyPath:(NSString *)keyPath ofObject:(id)object
                        change:(NSDictionary *)change context:(void *)context {
    if (context != &appearanceContext) {
        [super observeValueForKeyPath:keyPath ofObject:object change:change context:context];
        return;
    }
    dispatch_async(dispatch_get_main_queue(), ^{
        BOOL dark = appIsDark();
        for (WKWebView *view in self->_views) [self applyToView:view dark:dark];
    });
}

- (void)applyToView:(WKWebView *)view dark:(BOOL)dark {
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

@end

// Called on the main thread for each finished page, including reloads and new reminder windows.
void mytip_follow_appearance(void *rawView, bool opaqueCard) {
    static MyTipAppearance *observer;
    if (!observer) observer = [MyTipAppearance new];
    WKWebView *view = (__bridge WKWebView *)rawView;
    [observer followView:view opaqueCard:opaqueCard];
}
