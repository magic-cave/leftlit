# Stands in for `ssh -L 127.0.0.1:<port>:… <alias> <command>` in the tunnel tests. The first argument
# picks how the Host behaves: serve, refuse_login, refuse_forward,
# refuse_other_forward, never_answer or drop_later.
use strict;
use warnings;
use IO::Select;
use IO::Socket::INET;

$| = 1;
my ($mode, @arguments) = @ARGV;
if ($mode eq "refuse_login") {
    print STDERR "me\@host: Permission denied (publickey).\n";
    exit 255;
}
sleep 60 if $mode eq "never_answer";
my ($forward) = grep { /^127\.0\.0\.1:/ } @arguments;
my $port = (split /:/, $forward)[1];
sub refuse_port {
    my ($refused) = @_;
    print STDERR "bind [127.0.0.1]:$refused: Address already in use\n";
    print STDERR "channel_setup_fwd_listener_tcpip: cannot listen to port: $refused\n";
}
refuse_port("${port}0") if $mode eq "refuse_other_forward";
my $listener = IO::Socket::INET->new(LocalAddr => "127.0.0.1", LocalPort => $port, Listen => 5, ReuseAddr => 1);
# Like ssh, goes on without the port.
refuse_port($port) unless $listener;
print "leftlit-tunnel-ready\n";
my $select = IO::Select->new(\*STDIN);
$select->add($listener) if $listener;
my @held;
while (my @ready = $select->can_read) {
    for my $handle (@ready) {
        if ($listener && $handle == $listener) {
            my $connection = $listener->accept;
            if ($mode eq "refuse_forward") {
                print STDERR "channel 2: open failed: administratively prohibited: open failed\n";
                close $connection;
            } else {
                push @held, $connection;
            }
        } elsif (sysread STDIN, my $line, 1024) {
            syswrite STDOUT, $line;
            if ($mode eq "drop_later") {
                select undef, undef, undef, 1;
                die "Timeout, server host not responding.\n";
            }
        } else {
            $select->remove(\*STDIN);
        }
    }
}
