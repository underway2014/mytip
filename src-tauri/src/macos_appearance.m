#import <Cocoa/Cocoa.h>
#import <WebKit/WebKit.h>
#include <stdbool.h>

static NSString *const styleKey = @"AppleInterfaceStyle";
static char styleObservation;

@interface MyTipAppearance : NSObject
- (void)followView:(WKWebView *)view opaqueCard:(BOOL)opaqueCard;
@end

@implementation MyTipAppearance {
    NSMapTable<WKWebView *, NSNumber *> *_views;
}

- (instancetype)init {
    if ((self = [super init])) {
        _views = [NSMapTable weakToStrongObjectsMapTable];
        [NSUserDefaults.standardUserDefaults addObserver:self forKeyPath:styleKey
            options:0 context:&styleObservation];
        [NSNotificationCenter.defaultCenter addObserver:self selector:@selector(systemChanged:)
            name:NSApplicationDidBecomeActiveNotification object:nil];
        [NSDistributedNotificationCenter.defaultCenter addObserver:self
            selector:@selector(systemChanged:) name:@"AppleInterfaceThemeChangedNotification"
            object:nil suspensionBehavior:NSNotificationSuspensionBehaviorDeliverImmediately];
    }
    return self;
}

- (void)dealloc {
    [NSUserDefaults.standardUserDefaults removeObserver:self forKeyPath:styleKey context:&styleObservation];
    [NSNotificationCenter.defaultCenter removeObserver:self];
    [NSDistributedNotificationCenter.defaultCenter removeObserver:self];
}

- (void)followView:(WKWebView *)view opaqueCard:(BOOL)opaqueCard {
    [_views setObject:@(opaqueCard) forKey:view];
    [self applyToView:view];
}

- (void)applyToView:(WKWebView *)view {
    NSUserDefaults *defaults = NSUserDefaults.standardUserDefaults;
    NSDictionary *global = [defaults persistentDomainForName:NSGlobalDomain];
    // Light normally has no key. The defaults search list also covers a missing global domain.
    id style = global ? global[styleKey] : [defaults stringForKey:styleKey];
    BOOL dark = [style isEqual:@"Dark"];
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
    // Defaults can notify on another thread. Re-read the latest value on the UI thread.
    dispatch_async(dispatch_get_main_queue(), ^{
        for (WKWebView *view in self->_views) [self applyToView:view];
    });
}

- (void)observeValueForKeyPath:(NSString *)path ofObject:(id)object
                        change:(NSDictionary *)change context:(void *)context {
    if (context == &styleObservation) [self systemChanged:nil];
    else [super observeValueForKeyPath:path ofObject:object change:change context:context];
}
@end

// Called on the main thread for each finished page, including reloads and new reminder windows.
void mytip_follow_appearance(void *rawView, bool opaqueCard) {
    static MyTipAppearance *observer;
    if (!observer) observer = [MyTipAppearance new];
    WKWebView *view = (__bridge WKWebView *)rawView;
    [observer followView:view opaqueCard:opaqueCard];
}
