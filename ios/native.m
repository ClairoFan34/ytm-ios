// What Aeri needs from UIKit, WebKit and AVFoundation on iOS, as plain C functions
// (src/ios.rs, ios/rfd). The blocking ones wait on their own thread, never the main one.
#import <AVFoundation/AVFoundation.h>
#import <AVKit/AVKit.h>
#import <Network/Network.h>
#import <UIKit/UIKit.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <WebKit/WebKit.h>
#include <stdbool.h>
#include <string.h>

static UIViewController *topController(void) {
    UIWindow *window = nil;
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes)
        if ([scene isKindOfClass:UIWindowScene.class])
            for (UIWindow *w in ((UIWindowScene *)scene).windows)
                if (w.isKeyWindow || !window) window = w;
    if (!window)
        for (UIWindow *w in UIApplication.sharedApplication.windows)
            if (w.isKeyWindow || !window) window = w;
    UIViewController *top = window.rootViewController;
    while (top.presentedViewController && !top.presentedViewController.isBeingDismissed) top = top.presentedViewController;
    return top;
}

// What the notch, the status bar and the home indicator take: top, left, bottom, right. Of the
// app's own window: a sheet or the keyboard can be the key one.
void aeri_safe_area(double *out) {
    static __weak UIWindow *window;
    if (!window)
        for (UIScene *scene in UIApplication.sharedApplication.connectedScenes)
            if ([scene isKindOfClass:UIWindowScene.class] && [scene.session.role isEqualToString:UIWindowSceneSessionRoleApplication])
                for (UIWindow *w in ((UIWindowScene *)scene).windows)
                    if (!window || w.isKeyWindow) window = w;
    UIEdgeInsets in = window ? window.safeAreaInsets : UIEdgeInsetsZero;
    // A phone on its side: UIKit goes on giving this window the upright edges after a turn, and
    // when it starts that way. The notch is at one side then; both are kept clear, as UIKit does
    // it, so a turn the other way moves nothing. The status bar is away (winit's view controller).
    CGSize size = window.bounds.size;
    if (size.width > size.height && UIDevice.currentDevice.userInterfaceIdiom == UIUserInterfaceIdiomPhone) {
        CGFloat side = MAX(in.left, in.right);
        // Under 40 it's a status bar alone: a phone with a home button has nothing in the way.
        if (side == 0 && in.top > 40) side = in.top;
        in = UIEdgeInsetsMake(0, side, in.bottom > 0 ? 21 : 0, side);
    }
    out[0] = in.top, out[1] = in.left, out[2] = in.bottom, out[3] = in.right;
}

static NSString *str(const char *s) { return s ? [NSString stringWithUTF8String:s] : @""; }

// ---- A web page in a sheet: the sign-ins and the lyrics check ----

typedef NS_ENUM(NSInteger, AeriWebKind) { AeriWebLogin, AeriWebChallenge };

@interface AeriWeb : UIViewController <WKNavigationDelegate, WKUIDelegate, WKScriptMessageHandler, UIAdaptivePresentationControllerDelegate>
@property AeriWebKind kind;
@property NSString *start, *home, *cookie, *script, *agent;
@property WKWebView *web;
@property (copy) void (^done)(NSString *);
@property BOOL shown;
@end

// What's running, kept alive until it ends.
static NSMutableSet<AeriWeb *> *running;

@implementation AeriWeb
- (void)begin {
    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    // Nothing of a sign-in stays behind: the app keeps the cookies it needs in the Keychain.
    config.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    if (self.script) {
        [config.userContentController addUserScript:[[WKUserScript alloc] initWithSource:self.script injectionTime:WKUserScriptInjectionTimeAtDocumentStart forMainFrameOnly:YES]];
        [config.userContentController addScriptMessageHandler:self name:@"aeri"];
    }
    self.web = [[WKWebView alloc] initWithFrame:CGRectMake(0, 0, 360, 640) configuration:config];
    // Without "Version/… Safari/…" YouTube Music takes it for an unknown browser.
    if (self.agent) self.web.customUserAgent = self.agent;
    self.web.navigationDelegate = self;
    self.web.UIDelegate = self;
    self.web.allowsBackForwardNavigationGestures = YES;
    [self.web loadRequest:[NSURLRequest requestWithURL:[NSURL URLWithString:self.start]]];
}
- (void)viewDidLoad {
    [super viewDidLoad];
    self.view.backgroundColor = UIColor.systemBackgroundColor;
    self.navigationItem.leftBarButtonItem = [[UIBarButtonItem alloc] initWithBarButtonSystemItem:UIBarButtonSystemItemCancel target:self action:@selector(cancel)];
    [self.web removeFromSuperview];
    self.web.frame = self.view.bounds;
    self.web.autoresizingMask = UIViewAutoresizingFlexibleWidth | UIViewAutoresizingFlexibleHeight;
    [self.view addSubview:self.web];
}
- (void)present {
    UIViewController *top = topController();
    if (self.shown || !self.done) return;
    if (!top) { [self finish:@"failed no window to show it in"]; return; }
    self.shown = YES;
    UINavigationController *nav = [[UINavigationController alloc] initWithRootViewController:self];
    nav.presentationController.delegate = self;
    [top presentViewController:nav animated:YES completion:nil];
}
- (void)cancel { [self finish:@"cancelled"]; }
- (void)presentationControllerDidDismiss:(UIPresentationController *)c { [self finish:@"cancelled"]; }
- (void)finish:(NSString *)result {
    void (^done)(NSString *) = self.done;
    if (!done) return;
    self.done = nil;
    [self.web stopLoading];
    [self.web.configuration.userContentController removeAllScriptMessageHandlers];
    [self.web removeFromSuperview];
    if (self.shown && self.presentingViewController) [self.presentingViewController dismissViewControllerAnimated:YES completion:nil];
    [running removeObject:self];
    done(result);
}
- (void)webView:(WKWebView *)web didFinishNavigation:(WKNavigation *)navigation {
    if (self.kind == AeriWebChallenge) { [self message:@"{\"type\":\"loaded\"}"]; return; }
    if (![web.URL.absoluteString hasPrefix:self.home]) return;
    NSString *host = web.URL.host.lowercaseString;
    [web.configuration.websiteDataStore.httpCookieStore getAllCookies:^(NSArray<NSHTTPCookie *> *cookies) {
        NSMutableArray<NSString *> *pairs = [NSMutableArray new];
        NSString *session = nil;
        for (NSHTTPCookie *c in cookies) {
            NSString *domain = c.domain.lowercaseString;
            while ([domain hasPrefix:@"."]) domain = [domain substringFromIndex:1];
            if (!domain.length || !([host isEqualToString:domain] || [host hasSuffix:[@"." stringByAppendingString:domain]])) continue;
            [pairs addObject:[NSString stringWithFormat:@"%@=%@", c.name, c.value]];
            if ([c.name isEqualToString:self.cookie]) session = c.value;
        }
        // Landing there signed out loads the page too; only a session has this cookie.
        if (!session) return;
        [self finish:[@"cookie " stringByAppendingString:[self.cookie isEqualToString:@"SAPISID"] ? [pairs componentsJoinedByString:@"; "] : session]];
    }];
}
- (void)failed:(NSError *)error {
    if (error.code == NSURLErrorCancelled || error.code == 102) return;
    // A sign-in stays open, so the person can go back or try again.
    if (self.kind == AeriWebChallenge) [self finish:[@"failed " stringByAppendingString:error.localizedDescription]];
}
- (void)webView:(WKWebView *)w didFailProvisionalNavigation:(WKNavigation *)n withError:(NSError *)e { [self failed:e]; }
- (void)webView:(WKWebView *)w didFailNavigation:(WKNavigation *)n withError:(NSError *)e { [self failed:e]; }
// A page that opens a new window opens it here.
- (WKWebView *)webView:(WKWebView *)web createWebViewWithConfiguration:(WKWebViewConfiguration *)c forNavigationAction:(WKNavigationAction *)a windowFeatures:(WKWindowFeatures *)f {
    if (!a.targetFrame) [web loadRequest:a.request];
    return nil;
}
- (void)userContentController:(WKUserContentController *)c didReceiveScriptMessage:(WKScriptMessage *)m {
    if ([m.body isKindOfClass:NSString.class]) [self message:m.body];
}
- (void)message:(NSString *)json {
    NSDictionary *v = [NSJSONSerialization JSONObjectWithData:[json dataUsingEncoding:NSUTF8StringEncoding] options:0 error:nil];
    if (![v isKindOfClass:NSDictionary.class]) return;
    NSString *type = [v[@"type"] isKindOfClass:NSString.class] ? v[@"type"] : @"";
    if ([type isEqualToString:@"turnstile-token"] && [v[@"token"] isKindOfClass:NSString.class]) [self finish:[@"token " stringByAppendingString:v[@"token"]]];
    else if ([type isEqualToString:@"turnstile-interactive"]) [self present];
    else if ([type isEqualToString:@"turnstile-timeout"]) [self finish:@"failed challenge timed out"];
    else if ([type isEqualToString:@"turnstile-expired"]) [self.web evaluateJavaScript:@"turnstile.reset()" completionHandler:nil];
    else if ([type isEqualToString:@"turnstile-error"]) {
        // Turnstile retries by itself; if that hasn't worked in 20 s, it won't.
        NSString *why = [NSString stringWithFormat:@"failed challenge error %@", v[@"error"]];
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 20 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{ [self finish:why]; });
    }
}
@end

static char *runWeb(AeriWeb *(^make)(void), int64_t limit) {
    if (NSThread.isMainThread) return strdup("failed called on the main thread");
    dispatch_semaphore_t wait = dispatch_semaphore_create(0);
    __block NSString *result = nil;
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!running) running = [NSMutableSet new];
        AeriWeb *web = make();
        web.done = ^(NSString *r) { result = r; dispatch_semaphore_signal(wait); };
        [running addObject:web];
        [web begin];
        if (web.kind == AeriWebLogin) [web present];
        else dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 20 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{ [web present]; });
        if (limit > 0) dispatch_after(dispatch_time(DISPATCH_TIME_NOW, limit * NSEC_PER_SEC), dispatch_get_main_queue(), ^{ [web finish:@"failed timed out waiting for verification"]; });
    });
    dispatch_semaphore_wait(wait, DISPATCH_TIME_FOREVER);
    return strdup(result.UTF8String ?: "cancelled");
}

char *aeri_web_login(const char *title, const char *start, const char *home, const char *cookie, const char *agent) {
    NSString *t = str(title), *s = str(start), *h = str(home), *c = str(cookie), *a = str(agent);
    return runWeb(^{
        AeriWeb *web = [AeriWeb new];
        web.kind = AeriWebLogin; web.title = t; web.start = s; web.home = h; web.cookie = c; web.agent = a;
        return web;
    }, 0);
}

char *aeri_web_challenge(const char *title, const char *url, const char *script) {
    NSString *t = str(title), *u = str(url), *j = str(script);
    return runWeb(^{
        AeriWeb *web = [AeriWeb new];
        web.kind = AeriWebChallenge; web.title = t; web.start = u; web.script = j;
        return web;
    }, 120);
}

// ---- Files ----

@interface AeriPicker : NSObject <UIDocumentPickerDelegate>
@property (copy) void (^done)(NSArray<NSURL *> *);
@end
static AeriPicker *picker;

@implementation AeriPicker
- (void)documentPicker:(UIDocumentPickerViewController *)c didPickDocumentsAtURLs:(NSArray<NSURL *> *)urls { [self end:urls]; }
- (void)documentPickerWasCancelled:(UIDocumentPickerViewController *)c { [self end:nil]; }
- (void)end:(NSArray<NSURL *> *)urls {
    void (^done)(NSArray<NSURL *> *) = self.done;
    self.done = nil;
    picker = nil;
    if (done) done(urls);
}
@end

char *aeri_pick_files(const char *extensions, bool many) {
    if (NSThread.isMainThread) return NULL;
    NSString *exts = str(extensions);
    dispatch_semaphore_t wait = dispatch_semaphore_create(0);
    __block NSArray<NSURL *> *picked = nil;
    dispatch_async(dispatch_get_main_queue(), ^{
        NSMutableArray<UTType *> *types = [NSMutableArray new];
        for (NSString *e in [exts componentsSeparatedByString:@","]) {
            UTType *type = e.length ? [UTType typeWithFilenameExtension:e] : nil;
            if (type) [types addObject:type];
        }
        if (!types.count) [types addObject:UTTypeItem];
        UIViewController *top = topController();
        if (picker || !top) { dispatch_semaphore_signal(wait); return; }
        picker = [AeriPicker new];
        picker.done = ^(NSArray<NSURL *> *urls) { picked = urls; dispatch_semaphore_signal(wait); };
        UIDocumentPickerViewController *c = [[UIDocumentPickerViewController alloc] initForOpeningContentTypes:types asCopy:YES];
        c.allowsMultipleSelection = many;
        c.delegate = picker;
        [top presentViewController:c animated:YES completion:nil];
    });
    dispatch_semaphore_wait(wait, DISPATCH_TIME_FOREVER);
    if (!picked.count) return NULL;
    NSMutableArray<NSString *> *paths = [NSMutableArray new];
    for (NSURL *u in picked) if (u.path) [paths addObject:u.path];
    return strdup([paths componentsJoinedByString:@"\n"].UTF8String);
}

void aeri_alert(const char *title, const char *text) {
    NSString *t = str(title), *m = str(text);
    dispatch_async(dispatch_get_main_queue(), ^{
        UIAlertController *a = [UIAlertController alertControllerWithTitle:t message:m preferredStyle:UIAlertControllerStyleAlert];
        [a addAction:[UIAlertAction actionWithTitle:@"OK" style:UIAlertActionStyleDefault handler:nil]];
        [topController() presentViewController:a animated:YES completion:nil];
    });
}

// ---- Sound, screen and links ----

// Music that goes on with the screen locked, the ring switch on silent or another app in front.
bool aeri_audio_session(void) {
    NSError *error = nil;
    AVAudioSession *s = AVAudioSession.sharedInstance;
    BOOL ok = [s setCategory:AVAudioSessionCategoryPlayback mode:AVAudioSessionModeDefault routeSharingPolicy:AVAudioSessionRouteSharingPolicyLongFormAudio options:0 error:&error];
    if (!ok) ok = [s setCategory:AVAudioSessionCategoryPlayback error:&error];
    ok = ok && [s setActive:YES error:&error];
    if (!ok) NSLog(@"aeri: audio session: %@", error);
    return ok;
}

void aeri_keep_screen_on(bool on) {
    dispatch_async(dispatch_get_main_queue(), ^{ UIApplication.sharedApplication.idleTimerDisabled = on; });
}

void aeri_car_event(const char *event);

static double keyboardHeight;
// The last word on the keyboard came as the phone turned: squashed, and no better one follows.
static bool keyboardTurned;

double aeri_keyboard_height(void) {
    if (!keyboardTurned) return keyboardHeight;
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:UIWindowScene.class]) continue;
        UIWindow *window = ((UIWindowScene *)scene).keyWindow;
        if (!window) continue;
        UIView *view = window.rootViewController.view ?: window;
        double up = CGRectGetHeight(view.bounds) - CGRectGetMinY(view.keyboardLayoutGuide.layoutFrame);
        // Put away, it keeps to the home bar.
        return up > view.safeAreaInsets.bottom + 1 ? up : 0;
    }
    return keyboardHeight;
}

// The window never loses the focus here, so coming back to the app is told apart (src/ui/catch_up.rs).
// By the phone's own scene: with CarPlay up, the application is in the foreground all along.
void aeri_watch_return(void) {
    // How far up the screen the keyboard reaches: nothing else says (src/ui/pages.rs).
    [NSNotificationCenter.defaultCenter addObserverForName:UIKeyboardWillChangeFrameNotification object:nil queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *n) {
        CGRect frame = [n.userInfo[UIKeyboardFrameEndUserInfoKey] CGRectValue];
        CGSize screen = UIScreen.mainScreen.bounds.size;
        keyboardTurned = fabs(CGRectGetWidth(frame) - screen.width) > 1 && CGRectGetWidth(frame) > 0;
        keyboardHeight = MAX(0, screen.height - CGRectGetMinY(frame));
    }];
    [NSNotificationCenter.defaultCenter addObserverForName:UISceneDidActivateNotification object:nil queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *n) {
        if ([n.object isKindOfClass:UIWindowScene.class]) aeri_car_event("\"Returned\"");
    }];
}

// Says whether there's a connection, now and each time that changes (src/ui/offline_mode.rs).
// `moved`: the phone is on another network than it last was, or on one again after none.
void aeri_watch_network(void (*now)(bool mobile, bool moved)) {
    static nw_path_monitor_t monitor;
    static int last; // 0 before the first, then what it goes over; -1 with no connection.
    if (monitor) return;
    monitor = nw_path_monitor_create();
    nw_path_monitor_set_queue(monitor, dispatch_get_main_queue());
    nw_path_monitor_set_update_handler(monitor, ^(nw_path_t path) {
        // Satisfiable: a connection comes up as soon as one is wanted.
        nw_path_status_t status = nw_path_get_status(path);
        bool on = status == nw_path_status_satisfied || status == nw_path_status_satisfiable;
        int over = !on ? -1
            : nw_path_uses_interface_type(path, nw_interface_type_wifi) ? 1
            : nw_path_uses_interface_type(path, nw_interface_type_cellular) ? 2
            : nw_path_uses_interface_type(path, nw_interface_type_wired) ? 3
            // A VPN, say: only its cost tells what it goes over.
            : nw_path_is_expensive(path) ? 5 : 4;
        if (on) now(over == 2 || over == 5, last && over != last);
        last = over;
        aeri_car_event(on ? "{\"Network\":true}" : "{\"Network\":false}");
    });
    nw_path_monitor_start(monitor);
}

// A tap felt under the finger: light for a button, firmer for a menu held open or a swipe.
char *aeri_app_icon(void) {
    return strdup(UIApplication.sharedApplication.alternateIconName.UTF8String ?: "");
}

void aeri_set_app_icon(const char *name) {
    NSString *icon = str(name);
    dispatch_async(dispatch_get_main_queue(), ^{
        [UIApplication.sharedApplication setAlternateIconName:icon.length ? icon : nil completionHandler:^(NSError *e) {
            if (e) NSLog(@"app icon %@: %@", icon, e);
        }];
    });
}

bool aeri_reduce_motion(void) {
    return UIAccessibilityIsReduceMotionEnabled();
}

void aeri_haptic(bool firm) {
    dispatch_async(dispatch_get_main_queue(), ^{
        static UIImpactFeedbackGenerator *light, *medium;
        if (!light) {
            light = [[UIImpactFeedbackGenerator alloc] initWithStyle:UIImpactFeedbackStyleLight];
            medium = [[UIImpactFeedbackGenerator alloc] initWithStyle:UIImpactFeedbackStyleMedium];
        }
        UIImpactFeedbackGenerator *g = firm ? medium : light;
        [g impactOccurred];
        // Ready for the next one, which then comes without a delay.
        [g prepare];
    });
}

// Says in the log that the list opened: the simulator never shows one.
@interface AeriRoutes : NSObject <AVRoutePickerViewDelegate>
@end
@implementation AeriRoutes
- (void)routePickerViewWillBeginPresentingRoutes:(AVRoutePickerView *)r { NSLog(@"aeri: the AirPlay list opens"); }
@end

static UIButton *buttonIn(UIView *view) {
    if ([view isKindOfClass:UIButton.class]) return (UIButton *)view;
    for (UIView *v in view.subviews) {
        UIButton *b = buttonIn(v);
        if (b) return b;
    }
    return nil;
}

// The system's list of AirPlay and Bluetooth speakers. It opens only from UIKit's own
// button, so one stands unseen behind Aeri's and is pressed for it.
void aeri_pick_route(double x, double y, double w, double h) {
    dispatch_async(dispatch_get_main_queue(), ^{
        static AVRoutePickerView *routes;
        static AeriRoutes *told;
        UIView *view = topController().view;
        if (!view) return;
        if (!routes) {
            routes = [AVRoutePickerView new];
            routes.delegate = told = [AeriRoutes new];
            routes.prioritizesVideoDevices = NO;
            routes.userInteractionEnabled = NO;
            routes.accessibilityElementsHidden = YES;
            routes.tintColor = routes.activeTintColor = UIColor.clearColor;
        }
        routes.frame = CGRectMake(x, y, w, h);
        if (routes.superview != view) [view addSubview:routes];
        [routes layoutIfNeeded];
        UIButton *button = buttonIn(routes);
        if (!button) NSLog(@"aeri: the AirPlay list has no button");
        [button sendActionsForControlEvents:UIControlEventTouchUpInside];
    });
}

char *aeri_device_name(void) { return strdup(UIDevice.currentDevice.name.UTF8String ?: ""); }

void aeri_open_url(const char *url) {
    NSURL *u = [NSURL URLWithString:str(url)];
    if (u) dispatch_async(dispatch_get_main_queue(), ^{ [UIApplication.sharedApplication openURL:u options:@{} completionHandler:nil]; });
}

// ---- Scenes ----

// The phone's window. winit makes it and moves it to this scene when it connects
// (vendor/winit, src/platform_impl/ios/window.rs), so there's little left to do here.
@interface AeriSceneDelegate : UIResponder <UIWindowSceneDelegate>
@end

// src/deeplink.rs
void aeri_opened_link(const char *url);
// ios/widget/App.swift
void aeri_widget_opened(const char *what);

static void opened(NSSet<UIOpenURLContext *> *links) {
    for (UIOpenURLContext *c in links) {
        if (c.URL.isFileURL) continue;
        // A lock screen button that iOS opened the app for (ios/widget/Widgets.swift).
        if ([c.URL.host isEqualToString:@"widget"]) aeri_widget_opened(c.URL.lastPathComponent.UTF8String ?: "");
        else aeri_opened_link(c.URL.absoluteString.UTF8String);
    }
}

@implementation AeriSceneDelegate
// Opened by a link: launched for it, or running already.
- (void)scene:(UIScene *)scene willConnectToSession:(UISceneSession *)session options:(UISceneConnectionOptions *)options { opened(options.URLContexts); }
- (void)scene:(UIScene *)scene openURLContexts:(NSSet<UIOpenURLContext *> *)links { opened(links); }
@end
