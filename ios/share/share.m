// ytm-ios in the share sheet: hands a shared link, or a text with one in it, to the app as
// aeri://open?link=… (src/deeplink.rs), which finds out what it leads to. It needs no App
// Group or other entitlement, so any signature will do.
#import <UIKit/UIKit.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <objc/message.h>

@interface AeriShare : UIViewController
@property BOOL began, ended;
@end

@implementation AeriShare
// Nothing of its own to show: the app comes up instead.
- (void)viewDidLoad {
    [super viewDidLoad];
    self.view.backgroundColor = UIColor.clearColor;
}

// Only now does the responder chain reach the application, which `open:` needs.
- (void)viewDidAppear:(BOOL)animated {
    [super viewDidAppear:animated];
    if (self.began) return;
    self.began = YES;
    NSItemProvider *link = nil, *text = nil;
    NSString *said = nil;
    for (NSExtensionItem *item in self.extensionContext.inputItems) {
        if (!said.length) said = item.attributedContentText.string;
        for (NSItemProvider *p in item.attachments) {
            BOOL url = [p hasItemConformingToTypeIdentifier:UTTypeURL.identifier] && ![p hasItemConformingToTypeIdentifier:UTTypeFileURL.identifier];
            if (url && !link) link = p;
            else if (!text && [p canLoadObjectOfClass:NSString.class]) text = p;
        }
    }
    void (^got)(NSString *) = ^(NSString *s) { dispatch_async(dispatch_get_main_queue(), ^{ [self open:s.length ? s : said]; }); };
    if (link) [link loadObjectOfClass:NSURL.class completionHandler:^(NSURL *u, NSError *e) { got(u.absoluteString); }];
    else if (text) [text loadObjectOfClass:NSString.class completionHandler:^(NSString *s, NSError *e) { got(s); }];
    else got(nil);
}

- (void)open:(NSString *)shared {
    // A long text has its link somewhere: just that is enough.
    NSDataDetector *links = [NSDataDetector dataDetectorWithTypes:NSTextCheckingTypeLink error:nil];
    if (shared.length > 2000) shared = [links firstMatchInString:shared options:0 range:NSMakeRange(0, shared.length)].URL.absoluteString;
    if (!shared.length) return [self say:@"There’s no link in what was shared." title:@"Nothing to open"];
    NSString *link = [shared stringByAddingPercentEncodingWithAllowedCharacters:NSCharacterSet.alphanumericCharacterSet];
    NSURL *url = [NSURL URLWithString:[@"aeri://open?link=" stringByAppendingString:link ?: @""]];
    void (^opened)(BOOL) = ^(BOOL ok) {
        NSLog(@"aeri: share: %@", ok ? @"opened the app" : @"the app didn't open");
        if (ok) [self end];
        else [self copied:shared];
    };
    // Apple gives a share extension no call of its own for this. The application at the end
    // of the responder chain takes it; should an iOS version refuse, the link is copied.
    UIResponder *r = self;
    while (r && ![r isKindOfClass:UIApplication.class]) r = r.nextResponder;
    SEL open = @selector(openURL:options:completionHandler:);
    if (![r respondsToSelector:open]) return opened(NO);
    ((void (*)(id, SEL, NSURL *, NSDictionary *, void (^)(BOOL)))objc_msgSend)(r, open, url, @{}, ^(BOOL ok) {
        dispatch_async(dispatch_get_main_queue(), ^{ opened(ok); });
    });
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{ opened(NO); });
}

- (void)copied:(NSString *)shared {
    if (self.ended) return;
    UIPasteboard.generalPasteboard.string = shared;
    NSString *app = [NSBundle.mainBundle objectForInfoDictionaryKey:@"CFBundleDisplayName"];
    [self say:[NSString stringWithFormat:@"The link is copied. Open %@ and paste it into Search.", app] title:[NSString stringWithFormat:@"%@ didn’t open", app]];
}

- (void)say:(NSString *)text title:(NSString *)title {
    if (self.ended) return;
    self.ended = YES;
    UIAlertController *a = [UIAlertController alertControllerWithTitle:title message:text preferredStyle:UIAlertControllerStyleAlert];
    [a addAction:[UIAlertAction actionWithTitle:@"OK" style:UIAlertActionStyleDefault handler:^(UIAlertAction *_) { [self.extensionContext completeRequestReturningItems:nil completionHandler:nil]; }]];
    [self presentViewController:a animated:YES completion:nil];
}

- (void)end {
    if (self.ended) return;
    self.ended = YES;
    [self.extensionContext completeRequestReturningItems:nil completionHandler:nil];
}
@end
