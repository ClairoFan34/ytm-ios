// A few lines of lyrics as a picture (src/ui/lyric_card.rs): the lines are picked from a
// list, the card is shown, and the share sheet sends or saves it. Text is set by UIKit, so
// every alphabet the system knows draws.
#import <UIKit/UIKit.h>
#include <stdint.h>

// ios/native.m: what the screen's edges take off the app's window.
void aeri_safe_area(double *out);

static const CGFloat kWidth = 1080, kHeight = 1350, kMargin = 88, kCover = 168, kGap = 30;

static NSParagraphStyle *paragraph(BOOL rtl, NSLineBreakMode wrap) {
    NSMutableParagraphStyle *p = [NSMutableParagraphStyle new];
    p.alignment = rtl ? NSTextAlignmentRight : NSTextAlignmentLeft;
    p.baseWritingDirection = rtl ? NSWritingDirectionRightToLeft : NSWritingDirectionLeftToRight;
    p.lineBreakMode = wrap;
    return p;
}

static UIColor *color(NSArray *rgb) {
    return [UIColor colorWithRed:[rgb[0] doubleValue] / 255 green:[rgb[1] doubleValue] / 255 blue:[rgb[2] doubleValue] / 255 alpha:1];
}

// `lines`: the picked ones, each {text, rtl}.
static UIImage *card(NSDictionary *about, NSArray<NSDictionary *> *lines, UIImage *cover) {
    UIGraphicsImageRendererFormat *format = [UIGraphicsImageRendererFormat new];
    format.scale = 1;
    format.opaque = YES;
    UIGraphicsImageRenderer *renderer = [[UIGraphicsImageRenderer alloc] initWithSize:CGSizeMake(kWidth, kHeight) format:format];
    return [renderer imageWithActions:^(UIGraphicsImageRendererContext *context) {
        CGContextRef cg = context.CGContext;
        NSArray *colors = @[ (id)color(about[@"colors"][0]).CGColor, (id)color(about[@"colors"][1]).CGColor ];
        CGColorSpaceRef space = CGColorSpaceCreateDeviceRGB();
        CGGradientRef gradient = CGGradientCreateWithColors(space, (__bridge CFArrayRef)colors, NULL);
        CGContextDrawLinearGradient(cg, gradient, CGPointZero, CGPointMake(kWidth * 0.3, kHeight), kCGGradientDrawsBeforeStartLocation | kCGGradientDrawsAfterEndLocation);
        CGGradientRelease(gradient);
        CGColorSpaceRelease(space);

        // The lines: as large as fits, and at the smallest size cut off with "…".
        CGFloat width = kWidth - 2 * kMargin;
        CGFloat room = kHeight - kCover - 3 * kMargin;
        NSStringDrawingOptions measure = NSStringDrawingUsesLineFragmentOrigin | NSStringDrawingUsesFontLeading;
        CGFloat size = 84, total = 0;
        NSMutableArray<NSAttributedString *> *texts = [NSMutableArray array];
        NSMutableArray<NSNumber *> *heights = [NSMutableArray array];
        for (;; size -= 4) {
            [texts removeAllObjects];
            [heights removeAllObjects];
            total = kGap * (lines.count - 1);
            for (NSDictionary *line in lines) {
                NSAttributedString *text = [[NSAttributedString alloc] initWithString:line[@"text"] attributes:@{
                    NSFontAttributeName : [UIFont systemFontOfSize:size weight:UIFontWeightBold],
                    NSForegroundColorAttributeName : UIColor.whiteColor,
                    NSParagraphStyleAttributeName : paragraph([line[@"rtl"] boolValue], NSLineBreakByWordWrapping),
                }];
                CGFloat height = ceil([text boundingRectWithSize:CGSizeMake(width, CGFLOAT_MAX) options:measure context:nil].size.height);
                [texts addObject:text];
                [heights addObject:@(height)];
                total += height;
            }
            if (total <= room || size <= 44) break;
        }
        CGFloat most = floor((room - kGap * (lines.count - 1)) / lines.count);
        BOOL cut = total > room;
        if (cut) {
            total = kGap * (lines.count - 1);
            for (NSUInteger i = 0; i < heights.count; i++) {
                heights[i] = @(MIN(heights[i].doubleValue, most));
                total += heights[i].doubleValue;
            }
        }
        CGFloat y = kMargin + MAX(0, (room - total) / 2);
        for (NSUInteger i = 0; i < texts.count; i++) {
            CGFloat height = heights[i].doubleValue;
            [texts[i] drawWithRect:CGRectMake(kMargin, y, width, height) options:measure | (cut ? NSStringDrawingTruncatesLastVisibleLine : 0) context:nil];
            y += height + kGap;
        }

        // The song: its cover, title and artist along the bottom, from the right for a
        // right-to-left title.
        BOOL rtl = [lines.firstObject[@"rtl"] boolValue];
        CGRect box = CGRectMake(rtl ? kWidth - kMargin - kCover : kMargin, kHeight - kMargin - kCover, kCover, kCover);
        CGContextSaveGState(cg);
        [[UIBezierPath bezierPathWithRoundedRect:box cornerRadius:20] addClip];
        [[UIColor colorWithWhite:1 alpha:0.12] setFill];
        CGContextFillRect(cg, box);
        if (cover && cover.size.width > 0 && cover.size.height > 0) {
            // The middle square of a wide one.
            CGFloat scale = kCover / MIN(cover.size.width, cover.size.height);
            CGSize drawn = CGSizeMake(cover.size.width * scale, cover.size.height * scale);
            [cover drawInRect:CGRectMake(CGRectGetMidX(box) - drawn.width / 2, CGRectGetMidY(box) - drawn.height / 2, drawn.width, drawn.height)];
        }
        CGContextRestoreGState(cg);
        CGFloat textX = rtl ? kMargin : CGRectGetMaxX(box) + 32;
        CGFloat textWidth = width - kCover - 32;
        [about[@"title"] drawWithRect:CGRectMake(textX, CGRectGetMinY(box) + 30, textWidth, 52) options:NSStringDrawingUsesLineFragmentOrigin | NSStringDrawingTruncatesLastVisibleLine attributes:@{
            NSFontAttributeName : [UIFont systemFontOfSize:42 weight:UIFontWeightSemibold],
            NSForegroundColorAttributeName : UIColor.whiteColor,
            NSParagraphStyleAttributeName : paragraph(rtl, NSLineBreakByTruncatingTail),
        } context:nil];
        [about[@"artist"] drawWithRect:CGRectMake(textX, CGRectGetMinY(box) + 90, textWidth, 46) options:NSStringDrawingUsesLineFragmentOrigin | NSStringDrawingTruncatesLastVisibleLine attributes:@{
            NSFontAttributeName : [UIFont systemFontOfSize:36 weight:UIFontWeightRegular],
            NSForegroundColorAttributeName : [UIColor colorWithWhite:1 alpha:0.72],
            NSParagraphStyleAttributeName : paragraph(rtl, NSLineBreakByTruncatingTail),
        } context:nil];
    }];
}

// ---- The finished card ----

@interface AeriCardShow : UIViewController
@property UIImage *image;
@end

@implementation AeriCardShow
- (void)viewDidLoad {
    [super viewDidLoad];
    self.view.backgroundColor = UIColor.systemBackgroundColor;
    self.navigationItem.rightBarButtonItem = [[UIBarButtonItem alloc] initWithBarButtonSystemItem:UIBarButtonSystemItemAction target:self action:@selector(share:)];
    UIImageView *view = [[UIImageView alloc] initWithImage:self.image];
    view.contentMode = UIViewContentModeScaleAspectFit;
    view.translatesAutoresizingMaskIntoConstraints = NO;
    view.isAccessibilityElement = YES;
    view.accessibilityLabel = self.title;
    [self.view addSubview:view];
    UILayoutGuide *safe = self.view.safeAreaLayoutGuide;
    [NSLayoutConstraint activateConstraints:@[
        [view.topAnchor constraintEqualToAnchor:safe.topAnchor constant:16],
        [view.bottomAnchor constraintEqualToAnchor:safe.bottomAnchor constant:-16],
        [view.leadingAnchor constraintEqualToAnchor:safe.leadingAnchor constant:16],
        [view.trailingAnchor constraintEqualToAnchor:safe.trailingAnchor constant:-16],
    ]];
}

- (void)share:(UIBarButtonItem *)from {
    UIActivityViewController *sheet = [[UIActivityViewController alloc] initWithActivityItems:@[ self.image ] applicationActivities:nil];
    if (UIDevice.currentDevice.userInterfaceIdiom == UIUserInterfaceIdiomPad) {
        // An iPad points it at the button.
        sheet.popoverPresentationController.barButtonItem = from;
        [self presentViewController:sheet animated:YES completion:nil];
        return;
    }
    // Over this app's own window, an iPhone lays the sheet out as if the screen were on its
    // side, and most of it is off the edge. From a window of its own it comes up as usual.
    UIWindowScene *scene = self.view.window.windowScene;
    if (!scene) return;
    UIWindow *over = [[UIWindow alloc] initWithWindowScene:scene];
    over.rootViewController = [UIViewController new];
    over.hidden = NO;
    // The handler holds the window until the sheet is gone.
    __weak UIActivityViewController *weakSheet = sheet;
    sheet.completionWithItemsHandler = ^(UIActivityType type, BOOL completed, NSArray *items, NSError *error) {
        over.hidden = YES;
        weakSheet.completionWithItemsHandler = nil;
    };
    [over.rootViewController presentViewController:sheet animated:YES completion:nil];
}
@end

// ---- Picking the lines ----

@interface AeriCardPick : UITableViewController
@property NSDictionary *about;
@property UIImage *cover;
@property NSMutableIndexSet *picked;
@property BOOL scrolled;
@end

@implementation AeriCardPick
- (void)viewDidLoad {
    [super viewDidLoad];
    self.navigationItem.leftBarButtonItem = [[UIBarButtonItem alloc] initWithTitle:self.about[@"strings"][@"cancel"] style:UIBarButtonItemStylePlain target:self action:@selector(cancel)];
    self.navigationItem.rightBarButtonItem = [[UIBarButtonItem alloc] initWithTitle:self.about[@"strings"][@"next"] style:UIBarButtonItemStyleDone target:self action:@selector(next)];
    [self.tableView registerClass:UITableViewCell.class forCellReuseIdentifier:@"line"];
    [self changed];
}

// Once there's a size to scroll in: the line being sung in the middle.
- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    if (self.scrolled || !self.tableView.window) return;
    self.scrolled = YES;
    if (self.picked.count)
        [self.tableView scrollToRowAtIndexPath:[NSIndexPath indexPathForRow:self.picked.firstIndex inSection:0] atScrollPosition:UITableViewScrollPositionMiddle animated:NO];
}

- (void)changed {
    NSString *pick = self.about[@"strings"][@"pick"];
    self.title = self.picked.count ? [NSString stringWithFormat:@"%@ (%lu/%@)", pick, (unsigned long)self.picked.count, self.about[@"maxLines"]] : pick;
    self.navigationItem.rightBarButtonItem.enabled = self.picked.count > 0;
}

- (NSInteger)tableView:(UITableView *)table numberOfRowsInSection:(NSInteger)section {
    return [self.about[@"lines"] count];
}

- (NSString *)tableView:(UITableView *)table titleForHeaderInSection:(NSInteger)section {
    return self.about[@"strings"][@"hint"];
}

- (UITableViewCell *)tableView:(UITableView *)table cellForRowAtIndexPath:(NSIndexPath *)path {
    UITableViewCell *cell = [table dequeueReusableCellWithIdentifier:@"line" forIndexPath:path];
    NSDictionary *line = self.about[@"lines"][path.row];
    UIListContentConfiguration *content = UIListContentConfiguration.cellConfiguration;
    content.attributedText = [[NSAttributedString alloc] initWithString:line[@"text"] attributes:@{
        NSFontAttributeName : [UIFont preferredFontForTextStyle:UIFontTextStyleBody],
        NSForegroundColorAttributeName : UIColor.labelColor,
        NSParagraphStyleAttributeName : paragraph([line[@"rtl"] boolValue], NSLineBreakByWordWrapping),
    }];
    content.textProperties.numberOfLines = 0;
    cell.contentConfiguration = content;
    BOOL on = [self.picked containsIndex:path.row];
    cell.accessoryType = on ? UITableViewCellAccessoryCheckmark : UITableViewCellAccessoryNone;
    cell.accessibilityTraits = on ? UIAccessibilityTraitButton | UIAccessibilityTraitSelected : UIAccessibilityTraitButton;
    return cell;
}

- (void)tableView:(UITableView *)table didSelectRowAtIndexPath:(NSIndexPath *)path {
    [table deselectRowAtIndexPath:path animated:YES];
    if ([self.picked containsIndex:path.row]) {
        [self.picked removeIndex:path.row];
    } else {
        __block NSUInteger length = [self.about[@"lines"][path.row][@"text"] length];
        [self.picked enumerateIndexesUsingBlock:^(NSUInteger i, BOOL *stop) { length += [self.about[@"lines"][i][@"text"] length]; }];
        // Full: a buzz says no. One line alone may be as long as it is.
        if (self.picked.count >= [self.about[@"maxLines"] unsignedIntegerValue] || (self.picked.count && length > [self.about[@"maxChars"] unsignedIntegerValue])) {
            [[UINotificationFeedbackGenerator new] notificationOccurred:UINotificationFeedbackTypeWarning];
            return;
        }
        [self.picked addIndex:path.row];
    }
    [table reconfigureRowsAtIndexPaths:@[ path ]];
    [self changed];
}

- (void)cancel {
    [self.navigationController dismissViewControllerAnimated:YES completion:nil];
}

- (void)next {
    AeriCardShow *show = [AeriCardShow new];
    show.title = self.about[@"strings"][@"card"];
    show.image = card(self.about, [self.about[@"lines"] objectsAtIndexes:self.picked], self.cover);
    [self.navigationController pushViewController:show animated:YES];
}
@end

// A phone on its side: UIKit gives what's over this app's window no inset for the notch, as
// it gives the window itself none after a turn (aeri_safe_area).
@interface AeriCardNav : UINavigationController
@end

@implementation AeriCardNav
- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    double edges[4];
    aeri_safe_area(edges);
    UIEdgeInsets added = self.additionalSafeAreaInsets, now = self.view.safeAreaInsets;
    CGFloat left = MAX(0, edges[1] - (now.left - added.left)), right = MAX(0, edges[3] - (now.right - added.right));
    if (left != added.left || right != added.right) self.additionalSafeAreaInsets = UIEdgeInsetsMake(0, left, 0, right);
}
@end

static void aeri_present_share(id item);

// The share sheet with a link (src/ui/actions.rs share_sheet). Same window as the card's
// share, for the same reason: over the app's own window an iPhone lays it out sideways.
void aeri_share_text(const char *text) {
    NSString *string = [NSString stringWithUTF8String:text];
    if (!string) return;
    // Once the menu has closed and the tap is over: a sheet presented in the tap itself is
    // dismissed at once.
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(0.4 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
        aeri_present_share(string);
    });
}

// The share sheet with a picture (src/ui/recap_share.rs). From any thread.
void aeri_share_png(const uint8_t *png, size_t len) {
    UIImage *image = [UIImage imageWithData:[NSData dataWithBytes:png length:len]];
    if (!image) return;
    dispatch_async(dispatch_get_main_queue(), ^{
        aeri_present_share(image);
    });
}

static void aeri_present_share(id item) {
    UIWindow *window = nil;
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes)
        if ([scene isKindOfClass:UIWindowScene.class] && [scene.session.role isEqualToString:UIWindowSceneSessionRoleApplication])
            for (UIWindow *w in ((UIWindowScene *)scene).windows)
                if (!window || w.isKeyWindow) window = w;
    if (!window.rootViewController || window.rootViewController.presentedViewController) return;
    UIActivityViewController *sheet = [[UIActivityViewController alloc] initWithActivityItems:@[ item ] applicationActivities:nil];
    if (UIDevice.currentDevice.userInterfaceIdiom == UIUserInterfaceIdiomPad) {
        sheet.popoverPresentationController.sourceView = window.rootViewController.view;
        sheet.popoverPresentationController.sourceRect = CGRectMake(CGRectGetMidX(window.bounds), CGRectGetMidY(window.bounds), 1, 1);
        [window.rootViewController presentViewController:sheet animated:YES completion:nil];
        return;
    }
    UIWindowScene *scene = window.windowScene;
    if (!scene) return;
    UIWindow *over = [[UIWindow alloc] initWithWindowScene:scene];
    over.rootViewController = [UIViewController new];
    over.hidden = NO;
    __weak UIActivityViewController *weakSheet = sheet;
    sheet.completionWithItemsHandler = ^(UIActivityType type, BOOL completed, NSArray *items, NSError *error) {
        over.hidden = YES;
        weakSheet.completionWithItemsHandler = nil;
    };
    [over.rootViewController presentViewController:sheet animated:YES completion:nil];
}

// On the main thread. `json`: see `request` in src/ui/lyric_card.rs.
void aeri_lyric_card(const char *json, const uint8_t *cover, size_t len) {
    NSData *data = [NSData dataWithBytes:json length:strlen(json)];
    NSDictionary *about = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
    if (!about) return;
    UIWindow *window = nil;
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes)
        if ([scene isKindOfClass:UIWindowScene.class] && [scene.session.role isEqualToString:UIWindowSceneSessionRoleApplication])
            for (UIWindow *w in ((UIWindowScene *)scene).windows)
                if (!window || w.isKeyWindow) window = w;
    UIViewController *top = window.rootViewController;
    // One at a time.
    if (!top || top.presentedViewController) return;

    AeriCardPick *pick = [[AeriCardPick alloc] initWithStyle:UITableViewStyleInsetGrouped];
    pick.about = about;
    pick.cover = len ? [UIImage imageWithData:[NSData dataWithBytes:cover length:len]] : nil;
    pick.picked = [NSMutableIndexSet indexSet];
    NSNumber *current = about[@"current"];
    if ([current isKindOfClass:NSNumber.class] && current.unsignedIntegerValue < [about[@"lines"] count])
        [pick.picked addIndex:current.unsignedIntegerValue];
    UINavigationController *nav = [[AeriCardNav alloc] initWithRootViewController:pick];
    nav.overrideUserInterfaceStyle = UIUserInterfaceStyleDark;
    [top presentViewController:nav animated:YES completion:nil];
}
